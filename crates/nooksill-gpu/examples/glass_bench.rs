//! What the glass sub-surfaces cost the CPU rasterizer.
//!
//! ```text
//! cargo run -p nooksill-gpu --release --example glass_bench -- [ppp]
//! ```
//!
//! ADR-119 measured the dock bar at 1424 triangles; the glass tiles, day discs
//! and settings cards added later are textured rounded fans, which is the most
//! expensive primitive a scanline rasterizer has. This times the panel painters
//! with and without a backdrop so the cost is a number rather than an estimate.
//!
//! No window and no GPU: `SoftRenderer` alone, so present and capture stay out of
//! the measurement. The per-piece rows isolate one fan from the panel around it.

use nooksill_gpu::frost::{self, Backdrop};
use nooksill_gpu::soft::SoftRenderer;
use nooksill_gpu::{calendar_win, cc_win};
use std::time::{Duration, Instant};

const FRAMES: usize = 90;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Median rather than mean: one scheduler hiccup should not set the headline.
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Smooth colour fields standing in for the blurred desktop.
fn backdrop_image(w: u32, h: u32) -> egui::ColorImage {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = f64::from(x) / f64::from(w.max(1));
            let v = f64::from(y) / f64::from(h.max(1));
            rgba.push((36.0 + 180.0 * u) as u8);
            rgba.push((54.0 + 130.0 * (1.0 - v)) as u8);
            rgba.push((110.0 + 120.0 * (0.6 * u + 0.4 * v)) as u8);
            rgba.push(255);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
}

fn raw_input(lw: f32, lh: f32, ppp: f32, t: f64) -> egui::RawInput {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(lw, lh),
        )),
        time: Some(t),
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

struct Row {
    name: String,
    tris: usize,
    tess: f64,
    raster: f64,
}

/// One scene's geometry and which layers carry a backdrop.
///
/// `sheet` is the whole-window layer the frost module already drew before this
/// change; `subs` is the new sub-surface layer. Splitting them is the point: the
/// difference between the two frost rows is what the glass tiles actually cost.
struct Scene {
    lw: f32,
    lh: f32,
    ppp: f32,
    sheet: Option<Backdrop>,
    subs: Option<Backdrop>,
}

/// One scene, tessellated and rasterized `FRAMES` times.
fn bench(
    ctx: &egui::Context,
    soft: &mut SoftRenderer,
    name: &str,
    s: Scene,
    mut draw: impl FnMut(&mut egui::Ui, Option<Backdrop>),
) -> Row {
    let (lw, lh, ppp) = (s.lw, s.lh, s.ppp);
    let mut tess = Vec::new();
    let mut raster = Vec::new();
    let mut tris = 0;
    for i in 0..FRAMES {
        let t0 = Instant::now();
        let mut out = ctx.run_ui(
            raw_input(lw, lh, ppp, 10.0 + f64::from(i as u32) * 0.016),
            |ui| {
                if let Some(bd) = s.sheet {
                    let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(lw, lh));
                    ui.painter()
                        .add(frost::round::image(full, 18.0, bd.tex, bd.win));
                }
                draw(ui, s.subs);
            },
        );
        let delta = std::mem::take(&mut out.textures_delta);
        let prims = ctx.tessellate(out.shapes, ppp);
        tris = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.indices.len() / 3,
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum();
        let t1 = Instant::now();
        soft.apply_textures(&delta);
        soft.clear();
        soft.paint(&prims, ppp);
        let t2 = Instant::now();
        tess.push(ms(t1 - t0));
        raster.push(ms(t2 - t1));
    }
    Row {
        name: name.to_owned(),
        tris,
        tess: median(&mut tess),
        raster: median(&mut raster),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nooksill_core::i18n::configure("", nooksill_platform::locale::ui_language_id());
    let ppp: f32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.5);
    let dark = true;
    let ctx = egui::Context::default();
    nooksill_gpu::panel_style::sync_prefs(&nooksill_core::config::Config::default());
    nooksill_gpu::panel_style::sync_accent(&nooksill_core::config::Config::default(), 0);

    println!("CPU rasterizer, glass sub-surfaces   ppp={ppp}   frames={FRAMES}");
    println!("(no GPU device, no window: tessellation + raster only)\n");

    // One fan on its own, at the two radii the UI actually uses: R_CARD for
    // panel tiles and 18 for settings cards.
    println!("per-piece cost (one textured rounded fan)");
    println!("  radius   tris    tess ms  raster ms");
    for radius in [12.0_f32, 18.0] {
        let (lw, lh) = (120.0, 120.0);
        let (w, h) = ((lw * ppp) as u32, (lh * ppp) as u32);
        let tex = ctx.load_texture(
            format!("bench-fan-{radius}"),
            backdrop_image(w, h),
            egui::TextureOptions::LINEAR,
        );
        let bd = Backdrop {
            tex: tex.id(),
            win: [lw, lh],
        };
        let mut soft = SoftRenderer::new(w, h);
        let s = Scene {
            lw,
            lh,
            ppp,
            sheet: None,
            subs: None,
        };
        let r = bench(&ctx, &mut soft, "fan", s, |ui, _| {
            let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 100.0));
            ui.painter()
                .add(frost::round::image(rect, radius, bd.tex, bd.win));
        });
        let tris = r.tris;
        println!(
            "  {radius:>6.1} {tris:>6} {:>10.3} {:>10.3}",
            r.tess, r.raster
        );
    }

    let tiles = nooksill_core::control::tiles(true, false);
    let toggles = cc_win::Toggles {
        wifi: Some(nooksill_platform::radio::WifiState {
            on: true,
            ssid: Some("NookSill 5G".to_owned()),
            signal: Some(82),
        }),
        bt_on: Some(true),
        location_on: Some(false),
    };
    let battery = nooksill_platform::audio::Battery::read();
    let (cw, ch) = cc_win::logical_size(tiles.len());
    let day = (2026, 11, 18);
    let (aw, ah) = calendar_win::SIZE;

    let mut rows: Vec<Row> = Vec::new();
    for (label, lw, lh) in [("control", cw, ch), ("calendar", aw, ah)] {
        let (w, h) = ((lw * ppp).ceil() as u32, (lh * ppp).ceil() as u32);
        let mut soft = SoftRenderer::new(w, h);
        let tex = ctx.load_texture(
            format!("bench-{label}"),
            backdrop_image(w, h),
            egui::TextureOptions::LINEAR,
        );
        let bd = Some(Backdrop {
            tex: tex.id(),
            win: [lw, lh],
        });
        // Three layers, so the new sub-surfaces are separated from the
        // whole-window sheet the frost module already drew.
        for (tag, sheet, subs) in [
            ("flat          ", None, None),
            ("frost sheet   ", bd, None),
            ("frost + glass ", bd, bd),
        ] {
            let name = format!("{label} {tag}");
            let s = Scene {
                lw,
                lh,
                ppp,
                sheet,
                subs,
            };
            rows.push(bench(&ctx, &mut soft, &name, s, |ui, b| {
                if label == "control" {
                    cc_win::paint_preview(
                        ui,
                        dark,
                        b,
                        &tiles,
                        60,
                        false,
                        battery,
                        Some(60),
                        &toggles,
                    );
                } else {
                    calendar_win::paint_preview(ui, dark, b, day, Some(24));
                }
            }));
        }
    }

    println!("\nwhole panel, median per frame");
    println!("  scene                tris    tess ms  raster ms   total ms");
    for r in &rows {
        let tris = r.tris;
        println!(
            "  {:<20} {tris:>6} {:>10.2} {:>10.2} {:>10.2}",
            r.name,
            r.tess,
            r.raster,
            r.tess + r.raster
        );
    }
    for group in rows.chunks(3) {
        if let [flat, sheet, glass] = group {
            let net = (glass.tess + glass.raster) - (sheet.tess + sheet.raster);
            println!(
                "\n{}: sheet alone {:+.2} ms; glass sub-surfaces {:+} tris, {:+.2} ms (net)",
                flat.name.split_whitespace().next().unwrap_or("panel"),
                (sheet.tess + sheet.raster) - (flat.tess + flat.raster),
                glass.tris as i64 - sheet.tris as i64,
                net
            );
        }
    }
    println!("\n60 fps needs a total under 16.67 ms; a panel is only open on demand.");
    Ok(())
}
