//! Shared drawing helpers for the backdrop probes.
//!
//! Pulled in with `#[path = "common/panel.rs"] mod panel;`.
//!
//! Everything here writes BGRA into a top-down 32-bit DIB, because GDI cannot
//! set the alpha byte itself: any per-pixel alpha has to be laid down by hand
//! and then blitted, never painted with a brush.

use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

/// A DIB plus the memory DC it is selected into, kept alive so the caller can
/// blit it or hand it to `UpdateLayeredWindow`.
pub struct Dib {
    pub mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Dib {
    pub unsafe fn dispose(self) {
        SelectObject(self.mem, self.old);
        let _ = DeleteDC(self.mem);
        let _ = DeleteObject(self.bmp.into());
    }
}

/// Builds a top-down 32-bit DIB and lets `fill` write premultiplied BGRA.
pub unsafe fn make_dib(hdc: HDC, w: i32, h: i32, fill: fn(&mut [u8], i32, i32)) -> Option<Dib> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp =
        CreateDIBSection(Some(hdc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
    if bmp.0.is_null() || bits.is_null() {
        return None;
    }
    let buf = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
    fill(buf, w, h);
    let mem = CreateCompatibleDC(Some(hdc));
    let old = SelectObject(mem, bmp.into());
    Some(Dib { mem, bmp, old })
}

/// Builds the DIB, blits it once, and tears it down.
pub fn blit_dib(hdc: HDC, w: i32, h: i32, fill: fn(&mut [u8], i32, i32)) {
    unsafe {
        if let Some(dib) = make_dib(hdc, w, h, fill) {
            let _ = BitBlt(hdc, 0, 0, w, h, Some(dib.mem), 0, 0, SRCCOPY);
            dib.dispose();
        }
    }
}

/// Coverage-antialiased rounded rect at alpha 190, with opaque content marks.
pub fn fill_panel(buf: &mut [u8], w: i32, h: i32) {
    let (inset, radius) = (24.0f32, 18.0f32);
    let (l, t, r, b) = (inset, inset, w as f32 - inset, h as f32 - inset);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = fx.clamp(l + radius, r - radius);
            let cy = fy.clamp(t + radius, b - radius);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - radius;
            let inside = fx > l && fx < r && fy > t && fy < b;
            let cov = if inside {
                (0.5 - d).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let a = (190.0 * cov) as u32;
            let (mut cr, mut cg, mut cb) = (24u32, 25, 30);
            // Opaque marks: an accent bar and three text-like lines.
            if inside && fy > t + 28.0 && fy < t + 40.0 && fx > l + 24.0 && fx < l + 140.0 {
                (cr, cg, cb) = (90, 150, 240);
            } else if inside
                && (fy - (t + 70.0)).rem_euclid(26.0) < 8.0
                && fx > l + 24.0
                && fx < r - 40.0
            {
                (cr, cg, cb) = (225, 228, 235);
            }
            let solid = (cr, cg, cb) != (24, 25, 30) && inside;
            let alpha = if solid { 255 } else { a };
            let i = ((y * w + x) * 4) as usize;
            buf[i] = (cb * alpha / 255) as u8;
            buf[i + 1] = (cg * alpha / 255) as u8;
            buf[i + 2] = (cr * alpha / 255) as u8;
            buf[i + 3] = alpha as u8;
        }
    }
}

/// Two scales on purpose: 64 px blocks survive any reasonable blur as soft
/// blobs, while the 3 px stripes only survive if nothing blurred them. A fine
/// checkerboard alone averages to a flat colour under blur, which reads exactly
/// like a solid fallback fill and proves nothing.
pub fn fill_checker(buf: &mut [u8], w: i32, h: i32) {
    for y in 0..h {
        for x in 0..w {
            let cell = (x / 64 + y / 64) % 2 == 0;
            let stripe = x % 97 < 3 || y % 89 < 3;
            let (r, g, b) = if stripe {
                (250u8, 250, 250)
            } else if cell {
                (20, 90, 200)
            } else {
                (240, 200, 40)
            };
            let i = ((y * w + x) * 4) as usize;
            buf[i] = b;
            buf[i + 1] = g;
            buf[i + 2] = r;
            buf[i + 3] = 255;
        }
    }
}
