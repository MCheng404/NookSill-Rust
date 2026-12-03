//! Text contrast on the glass sub-surfaces, measured from rendered pixels.
//!
//! The ink colours are opaque, so a glyph's rendered colour is exactly the
//! `PanelStyle` ink. Only the surface behind it needs measuring, and that is
//! sampled from a real render rather than modelled: the blend space egui uses
//! for `rect_filled` over a texture is not something to assume.
//!
//! Sweeps a flat backdrop from black to white, because the adverse extreme is
//! what breaks readability -- dark ink over a dark desktop in light mode, and
//! light ink over a bright desktop in dark mode.
//!
//! ```text
//! cargo run --release -p nooksill-gpu --example glass_read -- [out_file]
//! ```

use nooksill_core::config::Config;
use nooksill_gpu::frame::FrameRenderer;
use nooksill_gpu::gpu::Gpu;
use nooksill_gpu::panel_style::PanelStyle;

const W: u32 = 360;
const H: u32 = 200;
const PPP: f32 = 1.0;
/// Card rects in logical px: plain glass, then the accent-bearing glass.
const PLAIN: (f32, f32, f32, f32) = (24.0, 24.0, 140.0, 120.0);
const ACCENT: (f32, f32, f32, f32) = (196.0, 24.0, 140.0, 120.0);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/glass_read.txt".to_string());
    let cfg = Config::default();
    nooksill_gpu::panel_style::sync_prefs(&cfg);
    let gpu = Gpu::new("")?;
    let mut log = String::new();
    log.push_str("backdrop  mode   plain_surface  ink   sub   faint | accent_surface  white\n");

    for lum in [0_u8, 32, 64, 96, 128, 160, 192, 224, 255] {
        for dark in [false, true] {
            let style = PanelStyle::from_cfg(&cfg, dark, true);
            let mut frame = FrameRenderer::new(&gpu, W, H, PPP)?;
            frame.set_frost(flat_image(lum));
            frame.set_frost_whole_window(true);
            frame.set_frost_corner(18.0);
            let bd = frame.frost_backdrop();
            let (rgba, _) = frame.render_rgba(&gpu, raw_input(), |ui| {
                let painter = ui.painter().clone();
                let rect = ui.max_rect();
                style.paint_frame(&painter, rect);
                let accent = egui::Color32::from_rgb(0, 120, 212);
                style.paint_glass(&painter, card(PLAIN), 12.0, bd, false);
                style.paint_glass_accent(&painter, card(ACCENT), 12.0, bd, accent);
            })?;
            let plain = sample(&rgba, PLAIN);
            let acc = sample(&rgba, ACCENT);
            let mode = if dark { "dark " } else { "light" };
            log.push_str(&format!(
                "{lum:>3}       {mode}  {:>3?}  {:>5.2} {:>5.2} {:>5.2} | {:>3?}  {:>5.2}\n",
                plain,
                contrast(style.ink(), plain),
                contrast(style.ink_sub(), plain),
                contrast(style.faint(), plain),
                acc,
                contrast(egui::Color32::WHITE, acc),
            ));
        }
    }
    std::fs::write(&out, &log)?;
    println!("{log}");
    Ok(())
}

fn card((x, y, w, h): (f32, f32, f32, f32)) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

/// Mean colour of the card's middle, away from its rim and corners.
fn sample(rgba: &[u8], (x, y, w, h): (f32, f32, f32, f32)) -> [u8; 3] {
    let x0 = (x + w * 0.35) as u32;
    let x1 = (x + w * 0.65) as u32;
    let y0 = (y + h * 0.35) as u32;
    let y1 = (y + h * 0.65) as u32;
    let (mut r, mut g, mut b, mut n) = (0_u64, 0_u64, 0_u64, 0_u64);
    for py in y0..y1 {
        for px in x0..x1 {
            let i = ((py * W + px) * 4) as usize;
            r += u64::from(rgba[i]);
            g += u64::from(rgba[i + 1]);
            b += u64::from(rgba[i + 2]);
            n += 1;
        }
    }
    let n = n.max(1);
    [(r / n) as u8, (g / n) as u8, (b / n) as u8]
}

/// WCAG 2.x contrast ratio.
fn contrast(ink: egui::Color32, surface: [u8; 3]) -> f64 {
    let a = luma([ink.r(), ink.g(), ink.b()]);
    let b = luma(surface);
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

fn luma([r, g, b]: [u8; 3]) -> f64 {
    let lin = |c: u8| {
        let s = f64::from(c) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn flat_image(lum: u8) -> egui::ColorImage {
    let px = [lum, lum, lum, 255];
    let mut rgba = Vec::with_capacity((W * H * 4) as usize);
    for _ in 0..(W * H) {
        rgba.extend_from_slice(&px);
    }
    egui::ColorImage::from_rgba_unmultiplied([W as usize, H as usize], &rgba)
}

fn raw_input() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(W as f32 / PPP, H as f32 / PPP),
        )),
        ..Default::default()
    }
}
