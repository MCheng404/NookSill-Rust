//! Click-through for the modes that drop `WS_EX_LAYERED`.
//!
//! A layered window gets hit-testing from DWM for free: clear pixels pass the
//! mouse to whatever is behind, which is how the dock's hover strip, its
//! reflection margin and every rounded corner stay clickable-through. A plain
//! window hit-tests its whole rectangle instead and never even receives
//! `WM_NCHITTEST`, so that behaviour has to be rebuilt from the frame's alpha.
//!
//! One bit per pixel, kept only while a non-layered mode is active: a full alpha
//! copy would cost a byte per pixel for a question that has a yes/no answer.

use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{HTTRANSPARENT, WM_NCHITTEST};

/// Per-window coverage of the last presented frame, in client coordinates.
struct Mask {
    width: i32,
    height: i32,
    /// Row-major bits; set means the pixel has non-zero alpha.
    bits: Vec<u64>,
}

impl Mask {
    fn covered(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return false;
        }
        let index = (y as usize) * (self.width as usize) + x as usize;
        // A short buffer means the coverage is not for this frame. Claiming
        // "covered" keeps the click rather than leaking it through solid pixels.
        let Some(word) = self.bits.get(index / 64) else {
            return true;
        };
        word & (1u64 << (index % 64)) != 0
    }
}

/// Registered by handle rather than owned by the presenter: `WM_NCHITTEST`
/// arrives in the window procedure, which has no path to the renderer.
static MASKS: Mutex<Vec<(isize, Mask)>> = Mutex::new(Vec::new());

/// Pack alpha coverage into `bits`, reusing the allocation across frames.
///
/// Split from [`publish`] so the caller can pack in the pass that already has
/// the pixels in cache: a separate walk over the frame measured 0.836 ms at
/// 1562x1260, which is memory bandwidth, not arithmetic.
pub fn pack(bgra: &[u8], pixels: usize, bits: &mut Vec<u64>) {
    let px = &bgra.as_chunks::<4>().0[..pixels.min(bgra.len() / 4)];
    bits.clear();
    bits.resize(px.len().div_ceil(64), 0);
    // One accumulator per 64 pixels: a per-pixel read-modify-write into the
    // word array measured 1.0 ms for a 560x380 frame, more than the present it
    // rides on. Packing into a register first removes that.
    for (word, group) in bits.iter_mut().zip(px.chunks(64)) {
        let mut packed = 0u64;
        for (bit, p) in group.iter().enumerate() {
            packed |= u64::from(p[3] != 0) << bit;
        }
        *word = packed;
    }
}

/// Publish coverage that [`pack`] already produced.
///
/// Returns without touching the stored bits when they are already current: a
/// steady frame repacks the same coverage, and copying it again would be a
/// full-frame-sized write for no change.
pub fn publish(hwnd: HWND, width: i32, height: i32, bits: &[u64]) {
    if width <= 0 || height <= 0 {
        return;
    }
    if let Ok(mut list) = MASKS.lock() {
        let handle = hwnd.0 as isize;
        match list.iter_mut().find(|(h, _)| *h == handle) {
            Some(slot) => {
                if slot.1.width == width && slot.1.height == height && slot.1.bits == bits {
                    return;
                }
                slot.1.width = width;
                slot.1.height = height;
                slot.1.bits.clear();
                slot.1.bits.extend_from_slice(bits);
            }
            None => list.push((
                handle,
                Mask {
                    width,
                    height,
                    bits: bits.to_vec(),
                },
            )),
        }
    }
}

/// Record which pixels of a premultiplied BGRA frame are non-clear.
pub fn update(hwnd: HWND, width: i32, height: i32, bgra: &[u8]) {
    if width <= 0 || height <= 0 {
        return;
    }
    let mut bits = Vec::new();
    pack(bgra, (width as usize) * (height as usize), &mut bits);
    publish(hwnd, width, height, &bits);
}

/// Forget a window's coverage, so a hidden window stops holding the bits.
pub fn clear(hwnd: HWND) {
    if let Ok(mut list) = MASKS.lock() {
        list.retain(|(h, _)| *h != hwnd.0 as isize);
    }
}

/// Whether a screen point lands on a clear pixel of a non-layered window.
///
/// False when no mask is registered, which keeps layered windows on their
/// original DWM hit-testing instead of overriding it with a stale answer.
pub fn is_clear(hwnd: HWND, screen: POINT) -> bool {
    let Ok(list) = MASKS.lock() else { return false };
    let Some((_, mask)) = list.iter().find(|(h, _)| *h == hwnd.0 as isize) else {
        return false;
    };
    let mut pt = screen;
    // SAFETY: `pt` is a live POINT and the handle belongs to this process.
    if !unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
        return false;
    }
    !mask.covered(pt.x, pt.y)
}

/// The `WM_NCHITTEST` answer for a non-layered window, or `None` to carry on.
///
/// One line at the top of each window procedure: the mask is keyed by handle, so
/// this needs none of the window's own state and can run before the userdata
/// lookup that every procedure starts with.
pub fn nchittest(hwnd: HWND, msg: u32, lparam: LPARAM) -> Option<LRESULT> {
    if msg != WM_NCHITTEST {
        return None;
    }
    // The point arrives packed as two signed 16-bit screen coordinates.
    let x = i32::from((lparam.0 & 0xFFFF) as u16 as i16);
    let y = i32::from(((lparam.0 >> 16) & 0xFFFF) as u16 as i16);
    is_clear(hwnd, POINT { x, y }).then_some(LRESULT(HTTRANSPARENT as isize))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x2 frame with one clear pixel, so both answers are exercised.
    fn mask() -> Mask {
        let bgra = [
            0, 0, 0, 255, //
            0, 0, 0, 0, //
            0, 0, 0, 1, //
            0, 0, 0, 255,
        ];
        let mut bits = vec![0u64; 1];
        for (i, px) in bgra.as_chunks::<4>().0.iter().enumerate() {
            if px[3] != 0 {
                bits[i / 64] |= 1u64 << (i % 64);
            }
        }
        Mask {
            width: 2,
            height: 2,
            bits,
        }
    }

    #[test]
    fn only_zero_alpha_counts_as_clear() {
        let m = mask();
        assert!(m.covered(0, 0));
        assert!(!m.covered(1, 0), "alpha 0 must fall through");
        assert!(m.covered(0, 1), "alpha 1 is still a hit");
    }

    #[test]
    fn points_outside_the_frame_fall_through() {
        let m = mask();
        for (x, y) in [(-1, 0), (0, -1), (2, 0), (0, 2)] {
            assert!(!m.covered(x, y), "{x},{y} is outside");
        }
    }
}
