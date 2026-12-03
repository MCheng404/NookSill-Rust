//! Layered-window presentation: DIB plus `UpdateLayeredWindow`.
//!
//! The window needs `WS_EX_LAYERED` and must not mix in
//! `SetLayeredWindowAttributes` (mutually exclusive). The DIB is BGRA with
//! premultiplied alpha, matching egui's blend output apart from channel order.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    UpdateLayeredWindow, UpdateLayeredWindowIndirect, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
};

use crate::gpu::GpuError;

mod alpha;
pub mod hit;
mod host;
mod target;

use target::Target;

/// Reflection parameters. Coordinates and sizes are physical pixels, relative to
/// the window's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflection {
    /// Top row of the mirrored source (the bar's top edge).
    pub src_top: i32,
    /// Height of the source region (the bar height).
    pub src_h: i32,
    /// Gap between the bar's bottom edge and the reflection.
    pub gap: i32,
    /// Total reflection height, i.e. the length of the fade.
    pub height: i32,
    /// Starting opacity, 0..1.
    pub opacity: f32,
}

/// Where the frosted material is allowed to appear, in physical pixels relative
/// to the window's top-left corner.
///
/// Only the system-backdrop mode needs it: there the material is a visual that
/// DWM fills, so it has to be told the silhouette. The other modes take their
/// shape from the frame's own alpha and ignore this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Corner radius in the same pixels; 0 leaves square corners.
    pub radius: f32,
}

/// Flip the `src_h` rows starting at `src_top` into the `gap` rows below them,
/// fading linearly downwards.
///
/// Free function so it can be tested: `LayeredPresenter` needs a GPU device.
/// `dst` is the whole frame in premultiplied BGRA, `w` the width in pixels.
pub fn mirror_rows(dst: &mut [u8], w: usize, h: i32, spec: Reflection) {
    let Reflection {
        src_top,
        src_h,
        gap,
        height,
        opacity,
    } = spec;
    let dst_start = src_top + src_h + gap;
    let rows = height.min(h - dst_start);
    if src_h <= 0 || height <= 0 || rows <= 0 || dst_start < 0 || src_top < 0 {
        return;
    }
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }

    for y in 0..rows {
        // The first destination row takes the source's last row: a mirror.
        let src_y = src_top + src_h - 1 - y;
        if src_y < 0 {
            break;
        }
        let fade = opacity * (1.0 - y as f32 / height as f32);
        let src_row = (src_y as usize) * w;
        let dst_row = ((dst_start + y) as usize) * w;
        for x in 0..w {
            let si = (src_row + x) * 4;
            let di = (dst_row + x) * 4;
            for c in 0..4 {
                let v = f32::from(dst[si + c]) * fade;
                dst[di + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

pub struct LayeredPresenter {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
    /// Which window surface the last present used, so the mode switch runs
    /// once per window rather than once per frame.
    surface: Target,
    /// Hit coverage of the last presented frame, reused across frames so the
    /// buffer is not reallocated every time.
    mask: Vec<u64>,
    /// Set when pixels changed after the coverage was taken.
    mask_stale: bool,
    /// Whether `mask` already describes the uploaded frame.
    mask_ready: bool,
    /// Composition tree for the host backdrop mode, built on first use and
    /// dropped when the mode changes away or the window is hidden.
    host: Option<host::HostTarget>,
    /// Silhouette for the system-backdrop material; empty means whole window.
    clips: Vec<Clip>,
}

impl std::fmt::Debug for LayeredPresenter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayeredPresenter")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl LayeredPresenter {
    pub fn new(width: i32, height: i32) -> Result<Self, GpuError> {
        if width <= 0 || height <= 0 {
            return Err(GpuError::Win32("Invalid DIB size"));
        }
        let screen = unsafe { GetDC(None) };
        if screen.0.is_null() {
            return Err(GpuError::Win32("GetDC(NULL)"));
        }
        let dc = unsafe { CreateCompatibleDC(Some(screen)) };
        unsafe {
            let _ = ReleaseDC(None, screen);
        };
        if dc.0.is_null() {
            return Err(GpuError::Win32("CreateCompatibleDC"));
        }

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // A negative biHeight makes the DIB top-down.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = match unsafe {
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        } {
            Ok(h) => h,
            Err(_) => {
                unsafe {
                    let _ = DeleteDC(dc);
                };
                return Err(GpuError::Win32("CreateDIBSection"));
            }
        };
        let old = unsafe { SelectObject(dc, HGDIOBJ(bmp.0)) };

        Ok(Self {
            dc,
            bmp,
            old,
            bits: bits as *mut u8,
            width,
            height,
            surface: Target::default(),
            mask: Vec::new(),
            mask_stale: false,
            mask_ready: false,
            host: None,
            clips: Vec::new(),
        })
    }

    /// Write padded RGBA rows straight into the DIB, swapping R/B.
    /// The present path never allocates a tightly packed intermediate buffer.
    pub fn upload_rgba_strided(&mut self, src: &[u8], src_stride: usize) {
        let row = self.width as usize * 4;
        let rows = self.height as usize;
        debug_assert!(src_stride >= row);
        debug_assert!(src.len() >= src_stride * rows.saturating_sub(1) + row);

        // SAFETY: `bits` owns rows*row bytes; source and DIB rows are 4-byte
        // aligned (wgpu readback is 256-byte aligned per row).
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, row * rows) };
        // Coverage rides on the same pass, so the non-layered modes get a mask
        // for this frame without a second walk over it. Only the reflection
        // used to mark it stale, so every window without one kept the
        // silhouette of its very first frame.
        let words = (self.width as usize * rows).div_ceil(64);
        self.mask.clear();
        self.mask.resize(words, 0);
        swap_rb_strided(dst, src, row, rows, src_stride, &mut self.mask);
        self.mask_ready = true;
    }

    /// Debug helper: read one pixel from the DIB (BGRA).
    #[must_use]
    pub fn debug_pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return [0; 4];
        }
        let idx = ((y as usize) * (self.width as usize) + x as usize) * 4;
        let slice = unsafe { std::slice::from_raw_parts(self.bits.add(idx), 4) };
        [slice[0], slice[1], slice[2], slice[3]]
    }

    /// Draw the reflection: flip the `src_h` rows at `src_top` into the `gap`
    /// rows below, fading downwards by `opacity`.
    ///
    /// The DIB is premultiplied BGRA, so scaling all four channels applies the
    /// fade without shifting color. Source and destination never overlap, so an
    /// in-place write is fine.
    pub fn mirror_below(&mut self, spec: Reflection) {
        let w = self.width as usize;
        let h = self.height;
        if w == 0 || h <= 0 {
            return;
        }
        // SAFETY: `bits` covers width*height BGRA pixels; `mirror_rows` clamps
        // every index into that range and breaks on out-of-range rows.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h as usize * 4) };
        mirror_rows(dst, w, h, spec);
        // The mirror writes alpha the upload never saw, so its coverage is no
        // longer the frame's. Only the dock draws a reflection.
        self.mask_stale = true;
    }

    /// Hand the frame to DWM. `x` / `y` are the window's top-left in screen
    /// coordinates, used only by the layered path: the other modes blit into a
    /// window that the caller has already positioned with `SetWindowPos`.
    pub fn present(&mut self, hwnd: HWND, x: i32, y: i32) -> Result<(), GpuError> {
        let mode = crate::frost::mode();
        self.surface.sync(hwnd, mode)?;
        if mode == crate::frost::Mode::Capture {
            // DWM hit-tests a layered window itself; a registered mask would
            // only go stale and override the right answer.
            hit::clear(hwnd);
        } else {
            let pixels = (self.width as usize) * (self.height as usize);
            // Length is part of validity: the upload packs only for the size it
            // saw, and the size can change before this present runs.
            if self.mask_stale || !self.mask_ready || self.mask.len() != pixels.div_ceil(64) {
                // SAFETY: `bits` holds width*height BGRA pixels here.
                let frame = unsafe { std::slice::from_raw_parts(self.bits, pixels * 4) };
                hit::pack(frame, pixels, &mut self.mask);
                self.mask_stale = false;
                self.mask_ready = true;
            }
            hit::publish(hwnd, self.width, self.height, &self.mask);
        }
        match mode {
            crate::frost::Mode::RedirectionAlpha => {
                self.host = None;
                return alpha::blit(hwnd, self.dc, self.width, self.height);
            }
            crate::frost::Mode::HostBackdrop => {
                return self.present_host(hwnd);
            }
            crate::frost::Mode::Capture => {
                // Leaving the tree behind would keep owning the surface, and
                // `UpdateLayeredWindow` would then have nothing to draw into.
                self.host = None;
            }
        }
        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
        .map_err(|_| GpuError::Win32("UpdateLayeredWindow"))
    }

    /// Declare the material's silhouette for the system-backdrop mode.
    ///
    /// Called every frame, so it reuses the buffer instead of allocating.
    pub fn set_material_clip(&mut self, clips: &[Clip]) {
        self.clips.clear();
        self.clips.extend_from_slice(clips);
    }

    /// Upload the DIB into the composition tree, building or resizing it first.
    ///
    /// The DIB stays the staging buffer: it is already premultiplied BGRA at the
    /// right size, which is exactly what the drawing surface takes, so the host
    /// backdrop changes the presenter and not the rendering pipeline.
    fn present_host(&mut self, hwnd: HWND) -> Result<(), GpuError> {
        let (w, h) = (self.width as u32, self.height as u32);
        match self.host.as_mut() {
            Some(target) => target.resize(w, h)?,
            None => self.host = Some(host::attach(hwnd, w, h)?),
        }
        self.host
            .as_mut()
            .expect("host target ensured above")
            .set_clips(&self.clips)?;
        // SAFETY: `bits` holds width*height BGRA pixels for this presenter.
        let frame =
            unsafe { std::slice::from_raw_parts(self.bits, (w as usize) * (h as usize) * 4) };
        self.host
            .as_mut()
            .expect("host target ensured above")
            .upload(frame)
    }

    /// Same as [`Self::present`], but declares `dirty` (DIB pixels) so DWM can
    /// skip uploading unchanged parts. `prcDirty` is a hint, not a contract.
    ///
    /// Layered path only: `prcDirty` is an `UpdateLayeredWindowIndirect` field
    /// with no equivalent in the other modes, so this bypasses the mode switch
    /// and must not be used as a general present entry point.
    pub fn present_dirty(&self, hwnd: HWND, x: i32, y: i32, dirty: RECT) -> Result<(), GpuError> {
        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &dst,
            psize: &size,
            hdcSrc: self.dc,
            pptSrc: &src,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty,
        };
        // SAFETY: every pointer in `info` refers to a live local binding.
        if unsafe { UpdateLayeredWindowIndirect(hwnd, &info) }.as_bool() {
            Ok(())
        } else {
            Err(GpuError::Win32("UpdateLayeredWindowIndirect"))
        }
    }
}

/// 0xAARRGGBB -> 0xAABBGGRR: keep A and G, swap R with B.
///
/// Pure so it can be tested without a window or a DC.
fn swap_rb(dst: &mut [u32], src: &[u32]) {
    debug_assert_eq!(dst.len(), src.len());
    for (d, s) in dst.iter_mut().zip(src) {
        *d = (*s & 0xFF00_FF00) | ((*s & 0x0000_00FF) << 16) | ((*s & 0x00FF_0000) >> 16);
    }
}

/// Swap R/B from padded source rows into a tightly packed destination, and
/// record alpha coverage into `bits` in the same pass.
///
/// Coverage rides along because the upload already reads every pixel: a separate
/// walk over the frame is memory bandwidth, not arithmetic. `bits` must hold
/// `ceil(row/4*rows / 64)` words and is overwritten, not merged.
/// Picks AVX2 when the CPU has it; the scalar path stays as reference.
fn swap_rb_strided(
    dst: &mut [u8],
    src: &[u8],
    row: usize,
    rows: usize,
    stride: usize,
    bits: &mut [u64],
) {
    bits.fill(0);
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is present, and the slice lengths are the caller's contract.
        unsafe { swap_rb_strided_avx2(dst, src, row, rows, stride, bits) };
        return;
    }
    swap_rb_strided_scalar(dst, src, row, rows, stride, bits);
}

/// Append `n` low bits of `v` at bit offset `at`, spanning at most two words.
#[inline]
fn put_bits(bits: &mut [u64], at: usize, v: u64, n: u32) {
    let (word, off) = (at / 64, (at % 64) as u32);
    bits[word] |= v << off;
    if off + n > 64 {
        bits[word + 1] |= v >> (64 - off);
    }
}

fn swap_rb_strided_scalar(
    dst: &mut [u8],
    src: &[u8],
    row: usize,
    rows: usize,
    stride: usize,
    bits: &mut [u64],
) {
    let pixels = row / 4;
    let (mut acc, mut held, mut at) = (0u64, 0u32, 0usize);
    for y in 0..rows {
        let s = &src[y * stride..y * stride + row];
        let d = &mut dst[y * row..(y + 1) * row];
        let s32 = unsafe { std::slice::from_raw_parts(s.as_ptr().cast::<u32>(), pixels) };
        let d32 = unsafe { std::slice::from_raw_parts_mut(d.as_mut_ptr().cast::<u32>(), pixels) };
        swap_rb(d32, s32);
        for p in d32 {
            acc |= u64::from(*p >> 24 != 0) << held;
            held += 1;
            if held == 64 {
                put_bits(bits, at, acc, 64);
                (acc, held, at) = (0, 0, at + 64);
            }
        }
        if held > 0 {
            put_bits(bits, at, acc, held);
            (acc, held, at) = (0, 0, at + held as usize);
        }
    }
}

/// Byte shuffle: [b0,b1,b2,b3] -> [b2,b1,b0,b3], i.e. B and R swapped.
/// The pattern repeats every 16 bytes, so it fits one `vpshufb` per 128-bit lane.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn swap_rb_strided_avx2(
    dst: &mut [u8],
    src: &[u8],
    row: usize,
    rows: usize,
    stride: usize,
    bits: &mut [u64],
) {
    use std::arch::x86_64::{
        __m256i, _mm256_and_si256, _mm256_castsi256_ps, _mm256_cmpeq_epi32, _mm256_loadu_si256,
        _mm256_movemask_ps, _mm256_set1_epi32, _mm256_setr_epi8, _mm256_shuffle_epi8,
        _mm256_storeu_si256,
    };
    let pixels = row / 4;
    let mask = _mm256_setr_epi8(
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15, 2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11,
        14, 13, 12, 15,
    );
    let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
    let zero = _mm256_set1_epi32(0);
    // Rows narrower than one vector fall back to the scalar path.
    if pixels < 8 {
        swap_rb_strided_scalar(dst, src, row, rows, stride, bits);
        return;
    }
    let (mut acc, mut held, mut at) = (0u64, 0u32, 0usize);
    for y in 0..rows {
        let s = src[y * stride..y * stride + row].as_ptr();
        let d = dst[y * row..(y + 1) * row].as_mut_ptr();
        let mut i = 0;
        while i + 8 <= pixels {
            let v = unsafe { _mm256_loadu_si256(s.add(i * 4).cast::<__m256i>()) };
            let r = _mm256_shuffle_epi8(v, mask);
            unsafe { _mm256_storeu_si256(d.add(i * 4).cast::<__m256i>(), r) };
            // One bit per 32-bit lane: the lane is zero once alpha is gone.
            let eq = _mm256_cmpeq_epi32(_mm256_and_si256(r, alpha), zero);
            let clear = _mm256_movemask_ps(_mm256_castsi256_ps(eq));
            acc |= u64::from((clear as u8) ^ 0xFF) << held;
            held += 8;
            if held == 64 {
                put_bits(bits, at, acc, 64);
                (acc, held, at) = (0, 0, at + 64);
            }
            i += 8;
        }
        // The tail cannot use the overlapping-store trick: it would count the
        // re-stored pixels twice in the coverage.
        while i < pixels {
            let p = unsafe { s.add(i * 4).cast::<u32>().read_unaligned() };
            let q = (p & 0xFF00_FF00) | ((p & 0x0000_00FF) << 16) | ((p & 0x00FF_0000) >> 16);
            unsafe { d.add(i * 4).cast::<u32>().write_unaligned(q) };
            acc |= u64::from(q >> 24 != 0) << held;
            held += 1;
            if held == 64 {
                put_bits(bits, at, acc, 64);
                (acc, held, at) = (0, 0, at + 64);
            }
            i += 1;
        }
        // Flush at the row edge so the next row starts word-aligned: a row
        // whose width is not a multiple of 8 would otherwise leave the vector
        // groups straddling the accumulator and run `held` past 64.
        if held > 0 {
            put_bits(bits, at, acc, held);
            (acc, held, at) = (0, 0, at + held as usize);
        }
    }
}

impl Drop for LayeredPresenter {
    fn drop(&mut self) {
        // The hit mask is keyed by window, so it has to go with the presenter:
        // `release_dib` drops this while the window is hidden, and a stale mask
        // would keep both the bits and the wrong click-through answer.
        if let Some(hwnd) = self.surface.window() {
            hit::clear(hwnd);
        }
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{mirror_rows, swap_rb, swap_rb_strided, swap_rb_strided_scalar, Reflection};

    /// 4 pixels wide, 6 rows: source rows 0..2 (row 0 = 100, row 1 = 50), the
    /// reflection starts at row 3 (gap=1) and is 3 rows tall.
    fn spec(src_top: i32, src_h: i32, gap: i32, height: i32, opacity: f32) -> Reflection {
        Reflection {
            src_top,
            src_h,
            gap,
            height,
            opacity,
        }
    }

    fn buffer() -> Vec<u8> {
        let mut v = vec![0u8; 4 * 6 * 4];
        for x in 0..4 {
            for c in 0..4 {
                v[x * 4 + c] = 100;
                v[(4 + x) * 4 + c] = 50;
            }
        }
        v
    }

    #[test]
    fn mirrors_and_fades_downwards() {
        let mut v = buffer();
        mirror_rows(&mut v, 4, 6, spec(0, 2, 1, 3, 1.0));
        let row = |y: usize| v[(y * 4) * 4];
        // Row 3 (first reflection row) takes the source's last row: 50, faded
        // by 1 - 0/3.
        assert_eq!(row(3), 50, "第一行该是源区的底行");
        // Row 4 takes the row above (100), faded by 1 - 1/3 ~ 0.667.
        assert_eq!(row(4), 67, "第二行往上回溯并按距离衰减");
        // Row 5: the source is exhausted, and the loop stops at a negative index.
        assert_eq!(row(5), 0, "源区用完之后不该凭空画东西");
    }

    #[test]
    fn keeps_gap_untouched() {
        let mut v = buffer();
        mirror_rows(&mut v, 4, 6, spec(0, 2, 1, 3, 1.0));
        // Row 2 is the gap (gap=1) and must stay untouched.
        assert_eq!(v[(2 * 4) * 4], 0, "空隙行不该被写");
    }

    #[test]
    fn zero_opacity_is_a_no_op() {
        let mut v = buffer();
        let before = v.clone();
        mirror_rows(&mut v, 4, 6, spec(0, 2, 1, 3, 0.0));
        assert_eq!(v, before);
    }

    #[test]
    fn refuses_to_write_past_the_buffer() {
        let mut v = buffer();
        // The reflection is taller than the buffer, so writing stops at its end.
        mirror_rows(&mut v, 4, 6, spec(0, 2, 1, 100, 1.0));
        assert_eq!(v.len(), 4 * 6 * 4);
    }

    /// SIMD path must be bit-identical to the scalar reference, including
    /// tails, rows narrower than one vector, and the coverage bits both emit.
    #[test]
    fn simd_path_matches_scalar_for_every_width() {
        let rows = 3usize;
        for px in (1..=40usize).chain([391, 1320]) {
            let row = px * 4;
            let stride = row + 12;
            let src: Vec<u8> = (0..stride * rows).map(|i| (i * 37 % 251) as u8).collect();
            let mut fast = vec![0u8; row * rows];
            let mut slow = vec![0u8; row * rows];
            let words = (px * rows).div_ceil(64);
            let mut fast_bits = vec![0u64; words];
            let mut slow_bits = vec![0u64; words];
            swap_rb_strided(&mut fast, &src, row, rows, stride, &mut fast_bits);
            swap_rb_strided_scalar(&mut slow, &src, row, rows, stride, &mut slow_bits);
            assert_eq!(fast, slow, "{px}px wide");
            assert_eq!(fast_bits, slow_bits, "{px}px wide coverage");
            // Coverage must also agree with the standalone packer, which is
            // what the reflection path still uses.
            let mut want = Vec::new();
            super::hit::pack(&fast, px * rows, &mut want);
            assert_eq!(fast_bits, want, "{px}px wide vs hit::pack");
        }
    }

    #[test]
    fn swap_rb_strided_skips_row_padding() {
        // Two 1-pixel rows, padded to 8 bytes each.
        let row = 4usize;
        let stride = 8usize;
        let pixels = [0xAABB_CCDDu32, 0, 0x1122_3344u32, 0];
        let src: Vec<u8> = pixels.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let mut dst = vec![0u8; row * 2];
        let mut bits = vec![0u64; 1];
        swap_rb_strided(&mut dst, &src, row, 2, stride, &mut bits);

        let mut expected = vec![0u8; row * 2];
        let packed = [0xAABB_CCDDu32, 0x1122_3344u32];
        let expected_u32 =
            unsafe { std::slice::from_raw_parts_mut(expected.as_mut_ptr().cast::<u32>(), 2) };
        swap_rb(expected_u32, &packed);
        assert_eq!(dst, expected);
    }

    /// Old present path (tight copy + swap) vs direct strided write.
    /// Prints numbers only; the result equality is asserted.
    #[test]
    fn strided_present_throughput() {
        if !crate::test_env::gpu() {
            return;
        }
        const W: usize = 1320;
        const H: usize = 1080;
        const REPS: usize = 20;
        let row = W * 4;
        let stride = row.div_ceil(256) * 256;
        let padded: Vec<u8> = (0..H * stride).map(|i| (i % 251) as u8).collect();
        let mut dst_old = vec![0u8; row * H];
        let mut dst_new = vec![0u8; row * H];

        // Old path allocates a tight buffer every frame, exactly like
        // `Offscreen::read_pixels` -> `unpad_rows`.
        let t0 = std::time::Instant::now();
        for _ in 0..REPS {
            let mut tight = Vec::with_capacity(row * H);
            for y in 0..H {
                tight.extend_from_slice(&padded[y * stride..y * stride + row]);
            }
            let s = unsafe { std::slice::from_raw_parts(tight.as_ptr().cast::<u32>(), W * H) };
            let d = unsafe {
                std::slice::from_raw_parts_mut(dst_old.as_mut_ptr().cast::<u32>(), W * H)
            };
            swap_rb(d, s);
        }
        let old = t0.elapsed();

        let t1 = std::time::Instant::now();
        let mut bits = vec![0u64; (W * H).div_ceil(64)];
        for _ in 0..REPS {
            swap_rb_strided(&mut dst_new, &padded, row, H, stride, &mut bits);
        }
        let new = t1.elapsed();

        println!(
            "old (tight copy + swap): {:.2} ms/frame | strided: {:.2} ms/frame | {:.2}x | equal={}",
            old.as_secs_f64() * 1000.0 / REPS as f64,
            new.as_secs_f64() * 1000.0 / REPS as f64,
            old.as_secs_f64() / new.as_secs_f64(),
            dst_old == dst_new
        );
        assert_eq!(dst_old, dst_new);
    }

    #[test]
    fn swap_rb_matches_byte_wise_reference() {
        // Edge cases: all zero, all ones, max alpha, single channels.
        let cases: [u32; 6] = [
            0x0000_0000,
            0xFFFF_FFFF,
            0xAABB_CCDD,
            0xFF00_0000,
            0x0000_00FF,
            0x0000_FF00,
        ];
        let mut got = [0u32; 6];
        swap_rb(&mut got, &cases);
        for (i, s) in cases.iter().enumerate() {
            let bytes = s.to_le_bytes(); // [r, g, b, a]
            let expect = u32::from_le_bytes([bytes[2], bytes[1], bytes[0], bytes[3]]);
            assert_eq!(got[i], expect, "case {i:#010X}");
        }
    }

    /// Compares throughput against the old byte-wise loop. Prints only: timings
    /// vary by machine, so asserting would be flaky. Ignored by default; run with
    /// `--ignored --nocapture`.
    #[test]
    fn swap_rb_throughput() {
        if !crate::test_env::gpu() {
            return;
        }
        const W: usize = 1320;
        const H: usize = 1080;
        const REPS: usize = 20;
        let n = W * H;
        let src: Vec<u32> = (0..n as u32)
            .map(|i| i.wrapping_mul(2_654_435_761))
            .collect();
        let mut dst = vec![0u32; n];
        let mut slow = vec![0u32; n];

        let t0 = std::time::Instant::now();
        for _ in 0..REPS {
            swap_rb(&mut dst, &src);
        }
        let fast = t0.elapsed();

        // The old loop is copied verbatim; a `to_le_bytes` stand-in would measure
        // different code and inflate the gain.
        let src_bytes = unsafe { std::slice::from_raw_parts(src.as_ptr().cast::<u8>(), n * 4) };
        let slow_bytes =
            unsafe { std::slice::from_raw_parts_mut(slow.as_mut_ptr().cast::<u8>(), n * 4) };
        let t1 = std::time::Instant::now();
        for _ in 0..REPS {
            for i in 0..n {
                let s = i * 4;
                slow_bytes[s] = src_bytes[s + 2];
                slow_bytes[s + 1] = src_bytes[s + 1];
                slow_bytes[s + 2] = src_bytes[s];
                slow_bytes[s + 3] = src_bytes[s + 3];
            }
        }
        let old = t1.elapsed();

        let mb = (n * 4 * REPS) as f64 / (1024.0 * 1024.0);
        println!(
            "u32 交换: {:.2} ms/帧 ({:.0} MB/s) | 旧逐字节: {:.2} ms/帧 ({:.0} MB/s) | 提速 {:.1}x | 结果一致={}",
            fast.as_secs_f64() * 1000.0 / REPS as f64,
            mb / fast.as_secs_f64(),
            old.as_secs_f64() * 1000.0 / REPS as f64,
            mb / old.as_secs_f64(),
            old.as_secs_f64() / fast.as_secs_f64(),
            dst == slow,
        );
        assert_eq!(dst, slow, "两种写法必须逐像素一致");
    }
}
