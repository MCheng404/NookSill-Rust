//! Frame-by-frame measurement of the settings window while it scrolls.
//!
//! ```text
//! cargo run -p nooksill-gpu --example scroll_bench --
//!     [frames] [frost|flat] [page] [dump.bmp|none] [scale%] [coast]
//! ```
//!
//! Three separate questions, because "the glass stutters" has more than one
//! possible cause and guessing between them is how the last few bugs happened:
//!
//! * `build` times only the UI closure, which is where the glass hook builds its
//!   rounded meshes. `total` adds tessellation, GPU work and readback. Comparing
//!   frost against flat isolates what the glass actually costs.
//! * `shift` is the vertical displacement that best aligns consecutive frames.
//!   Smooth scrolling gives a steady number; a stutter alternates 0 and 2x.
//! * `repaint` is what egui asked for next. `MAX` while an animation is still
//!   running would mean the real window stops repainting mid-scroll.
//!
//! Two traps this probe had to close, both of which produced a convincing but
//! false "it stutters" reading:
//!
//! * The page header and the live preview above the cards do NOT scroll. Mixing
//!   them into the alignment anchors it to zero shift, so the moving rows are
//!   detected from variance across the run instead of being hardcoded.
//! * Feeding a wheel event every frame keeps egui's scroll easing alive forever.
//!   `coast` stops feeding after a third of the run so the tail can settle.

#[path = "common/bmp.rs"]
mod bmp;

use std::time::Instant;

use nooksill_core::config::Config;
use nooksill_gpu::frame::FrameRenderer;
use nooksill_gpu::gpu::Gpu;
use nooksill_gpu::settings_win::{shell_with_frost, LOGICAL_SIZE};
use nooksill_settings::{Outcome, Page, SettingsState};

/// Horizontal slice of the content column, clear of the nav rail.
const BAND_X: (f32, f32) = (0.36, 0.94);
/// A row counts as moving if its luma swings at least this much over the run.
const MOVE_EPS: f32 = 2.0;
const MAX_SHIFT: i32 = 400;

struct Sample {
    build_ms: f64,
    total_ms: f64,
    diff: f64,
    repaint: String,
    sig: Vec<f32>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nooksill_core::i18n::configure("", nooksill_platform::locale::ui_language_id());
    let mut args = std::env::args().skip(1);
    let frames: usize = args
        .next()
        .and_then(|a| a.parse().ok())
        .unwrap_or(40)
        .clamp(6, 400);
    let mode = args.next().unwrap_or_else(|| "frost".to_owned());
    let frost = mode != "flat";
    // Accept the enum name as well as the localized title, so a probe run does
    // not depend on the current UI language.
    let page = args
        .next()
        .and_then(|name| {
            Page::ALL
                .into_iter()
                .find(|p| p.title() == name || format!("{p:?}") == name)
        })
        .unwrap_or(Page::Appearance);
    let dump = args.next().filter(|a| a != "none");
    // The real window runs at the user's UI scale; at 100% most pages fit and
    // there is nothing to scroll, which would silently measure nothing.
    let ppp = args
        .next()
        .and_then(|a| a.parse::<f32>().ok())
        .map_or(1.75, |v| (v / 100.0).clamp(0.8, 3.0));
    let coast = args.next().is_some_and(|a| a == "coast");

    let (lw, lh) = LOGICAL_SIZE;
    let (w, h) = ((lw * ppp) as u32, (lh * ppp) as u32);
    let gpu = Gpu::new("")?;
    let mut frame = FrameRenderer::new(&gpu, w, h, ppp)?;
    frame.ctx().set_theme(egui::Theme::Dark);

    let mut cfg = Config::defaults();
    let mut state = SettingsState {
        page,
        config_dir: r"C:\Users\you\AppData\Roaming\NookSill".to_owned(),
        monitors: vec!["DISPLAY1  1920x1080".to_owned()],
        adapters: vec!["AMD Radeon(TM) 610M".to_owned()],
        active_adapter: "AMD Radeon(TM) 610M".to_owned(),
        ..SettingsState::default()
    };
    let mut out = Outcome::default();

    let wallpaper = |x: u32, y: u32| -> [u8; 3] {
        let t =
            (x as f32 / w.max(1) as f32 * 0.75 + y as f32 / h.max(1) as f32 * 0.25).clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| (a + (b - a) * t).round() as u8;
        [lerp(236.0, 26.0), lerp(232.0, 32.0), lerp(214.0, 46.0)]
    };
    if frost {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = wallpaper(x, y);
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        frame.set_frost(egui::ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            &rgba,
        ));
        frame.set_frost_whole_window(true);
        frame.set_frost_corner(20.0);
    }
    let backdrop = frame.frost_backdrop();

    // Pointer has to sit over the scrolling content or the wheel goes nowhere.
    let over = egui::pos2(lw * 0.65, lh * 0.75);
    for t in [0.0_f64, 0.2, 0.4] {
        let mut raw = raw_input((w, h), ppp, t);
        raw.events.push(egui::Event::PointerMoved(over));
        let _ = frame.render_rgba(&gpu, raw, |ui| {
            shell_with_frost(ui, &mut state, &mut cfg, &mut out, backdrop)
        })?;
    }

    let mut samples: Vec<Sample> = Vec::new();
    let mut last_pixels: Option<Vec<u8>> = None;
    for i in 0..frames {
        let mut raw = raw_input((w, h), ppp, 1.0 + i as f64 / 60.0);
        raw.events.push(egui::Event::PointerMoved(over));
        let dir = if i < frames / 2 { -1.0 } else { 1.0 };
        if !coast || i < frames / 3 {
            raw.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dir),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::default(),
            });
        }

        let t0 = Instant::now();
        let mut build_us = 0u128;
        let (pixels, outcome) = frame.render_rgba(&gpu, raw, |ui| {
            let b = Instant::now();
            shell_with_frost(ui, &mut state, &mut cfg, &mut out, backdrop);
            build_us = b.elapsed().as_micros();
        })?;
        let total_us = t0.elapsed().as_micros();

        samples.push(Sample {
            build_ms: build_us as f64 / 1000.0,
            total_ms: total_us as f64 / 1000.0,
            diff: last_pixels.as_ref().map_or(0.0, |p| mean_diff(p, &pixels)),
            repaint: if outcome.repaint_delay == std::time::Duration::MAX {
                "MAX".to_owned()
            } else {
                format!("{:.1}ms", outcome.repaint_delay.as_secs_f64() * 1000.0)
            },
            sig: signature(&pixels, w, h),
        });
        last_pixels = Some(pixels);
    }

    let band = moving_band(&samples);
    println!("{mode} / {page:?} / {w}x{h} @ {ppp} / {frames} frames, coast={coast}");
    match band {
        Some((a, b)) => println!(
            "moving rows {a}..{} of {} (header and preview excluded)\n",
            b,
            samples[0].sig.len()
        ),
        None => println!("NO MOVING ROWS: this page does not scroll at this scale\n"),
    }
    println!(
        "{:>5} {:>9} {:>9} {:>7} {:>9}  repaint",
        "frame", "build_ms", "total_ms", "shift", "diff"
    );
    let mut shifts = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        let shift = match (band, i.checked_sub(1)) {
            (Some((a, b)), Some(p)) => best_shift(&samples[p].sig, &s.sig, a, b),
            _ => 0,
        };
        println!(
            "{i:>5} {:>9.2} {:>9.2} {shift:>7} {:>9.2}  {}",
            s.build_ms, s.total_ms, s.diff, s.repaint
        );
        if i > 0 {
            shifts.push(shift);
        }
    }

    let mut builds: Vec<f64> = samples.iter().map(|s| s.build_ms).collect();
    let mut totals: Vec<f64> = samples.iter().map(|s| s.total_ms).collect();
    println!(
        "\n{:<10} {:>8} {:>8} {:>8} {:>8}",
        "ms", "min", "median", "p95", "max"
    );
    report("build", &mut builds);
    report("total", &mut totals);
    let steady: Vec<i32> = shifts.iter().copied().filter(|s| *s != 0).collect();
    let zeros = shifts.iter().filter(|s| **s == 0).count();
    println!(
        "\nshift: {} non-zero of {}, median {}, min {}, max {}",
        steady.len(),
        shifts.len(),
        median_i(&steady),
        steady.iter().min().copied().unwrap_or(0),
        steady.iter().max().copied().unwrap_or(0)
    );
    println!("zero-shift frames: {zeros}");
    if let (Some(path), Some(pixels)) = (dump, last_pixels) {
        bmp::write_bmp(&path, w, h, &pixels, wallpaper)?;
        println!("last frame -> {path}");
    }
    Ok(())
}

/// Longest contiguous run of rows that actually change during the run. The
/// header and the live preview sit above the cards and never move; including
/// them pins the alignment to zero and fakes a stutter.
fn moving_band(samples: &[Sample]) -> Option<(usize, usize)> {
    let n = samples.first()?.sig.len();
    let mut best = (0usize, 0usize);
    let mut start = None;
    for y in 0..n {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for s in samples {
            lo = lo.min(s.sig[y]);
            hi = hi.max(s.sig[y]);
        }
        if hi - lo > MOVE_EPS {
            let s = *start.get_or_insert(y);
            if y - s > best.1 - best.0 {
                best = (s, y);
            }
        } else {
            start = None;
        }
    }
    (best.1 - best.0 > 32).then_some(best)
}

fn report(label: &str, v: &mut [f64]) {
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[(((v.len() - 1) as f64) * q).round() as usize];
    println!(
        "{label:<10} {:>8.2} {:>8.2} {:>8.2} {:>8.2}",
        v[0],
        at(0.5),
        at(0.95),
        v[v.len() - 1]
    );
}

fn median_i(v: &[i32]) -> i32 {
    if v.is_empty() {
        return 0;
    }
    let mut s = v.to_vec();
    s.sort_unstable();
    s[s.len() / 2]
}

/// Mean luma per row inside the content column: a cheap 1-D fingerprint that
/// survives horizontal noise but moves with the content.
fn signature(pixels: &[u8], w: u32, h: u32) -> Vec<f32> {
    let x0 = (w as f32 * BAND_X.0) as u32;
    let x1 = (w as f32 * BAND_X.1) as u32;
    let span = (x1 - x0).max(1) as f32;
    (0..h)
        .map(|y| {
            let mut sum = 0f32;
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                sum += 0.299 * pixels[i] as f32
                    + 0.587 * pixels[i + 1] as f32
                    + 0.114 * pixels[i + 2] as f32;
            }
            sum / span
        })
        .collect()
}

/// Vertical displacement of `cur` relative to `prev`, by least absolute
/// difference restricted to the moving band.
fn best_shift(prev: &[f32], cur: &[f32], a: usize, b: usize) -> i32 {
    let n = prev.len().min(cur.len()) as i32;
    let mut best = 0;
    let mut best_cost = f32::MAX;
    for d in -MAX_SHIFT..=MAX_SHIFT {
        let lo = (a as i32).max(d).max(0);
        let hi = (b as i32).min(n + d).min(n);
        if hi - lo < 32 {
            continue;
        }
        let mut cost = 0f32;
        for y in lo..hi {
            cost += (cur[y as usize] - prev[(y - d) as usize]).abs();
        }
        cost /= (hi - lo) as f32;
        if cost < best_cost {
            best_cost = cost;
            best = d;
        }
    }
    best
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() {
        return f64::NAN;
    }
    let mut sum = 0u64;
    let mut n = 0u64;
    for i in (0..a.len()).step_by(4) {
        for c in 0..3 {
            sum += a[i + c].abs_diff(b[i + c]) as u64;
            n += 1;
        }
    }
    sum as f64 / n.max(1) as f64
}

fn raw_input(size: (u32, u32), ppp: f32, time: f64) -> egui::RawInput {
    let (w, h) = size;
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w as f32 / ppp, h as f32 / ppp),
        )),
        time: Some(time),
        ..Default::default()
    };
    raw.viewports.insert(
        egui::ViewportId::ROOT,
        egui::ViewportInfo {
            native_pixels_per_point: Some(ppp),
            ..Default::default()
        },
    );
    raw
}
