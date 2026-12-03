//! Shape builders and pixel conversions for the host-backdrop shape probe.

use nooksill_gpu::present::Clip;

use super::{H, W};

/// A dock-like frame: a bar in the upper half, a faded reflection under it and
/// clear margins everywhere else, which is how the real dock window is laid out.
pub fn dock_clip() -> Clip {
    Clip {
        x: 40.0,
        y: 16.0,
        w: (W - 80) as f32,
        h: 120.0,
        radius: 22.0,
    }
}

pub fn fill_dock(buf: &mut [u8], w: i32, h: i32) {
    fill_dock_tint(buf, w, h, [90, 150, 240]);
}

pub fn fill_dock_tint(buf: &mut [u8], w: i32, h: i32, tint: [u32; 3]) {
    let (l, r) = (40.0f32, w as f32 - 40.0);
    let (t, b) = (16.0f32, 136.0);
    let radius = 22.0f32;
    let refl_top = b + 8.0;
    let refl_h = 56.0f32;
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
            let mut alpha = (190.0 * cov) as u32;
            let (mut cr, mut cg, mut cb) = (24u32, 25, 30);
            // Icons: opaque squares, so the bar has content that must stay sharp.
            if inside && fy > t + 26.0 && fy < b - 26.0 {
                let slot = (fx - l - 24.0).rem_euclid(76.0);
                if slot < 52.0 && fx > l + 24.0 && fx < r - 24.0 {
                    (cr, cg, cb) = (tint[0], tint[1], tint[2]);
                    alpha = 255;
                }
            }
            // Reflection: the bar mirrored downward with a fading alpha.
            if !inside && fy > refl_top && fy < refl_top + refl_h && fx > l && fx < r {
                let fade = 1.0 - (fy - refl_top) / refl_h;
                alpha = (70.0 * fade) as u32;
                (cr, cg, cb) = (tint[0], tint[1], tint[2]);
            }
            let i = ((y * w + x) * 4) as usize;
            buf[i] = (cb * alpha / 255) as u8;
            buf[i + 1] = (cg * alpha / 255) as u8;
            buf[i + 2] = (cr * alpha / 255) as u8;
            buf[i + 3] = alpha as u8;
        }
    }
}

pub fn drawn(fill: fn(&mut [u8], i32, i32)) -> Vec<u8> {
    let mut buf = vec![0u8; (W * H * 4) as usize];
    fill(&mut buf, W, H);
    buf
}

pub fn to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = bgra.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    out
}
