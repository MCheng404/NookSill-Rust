//! Renders the group, quick-note and resource panels offscreen to BMPs.
//!
//! ```text
//! cargo run -p nooksill-gpu --example panels_shot -- out_dir [light]
//! ```
//!
//! Uses the same paint functions as the real windows (`group_win::paint_preview`,
//! `note_win::paint_preview`) without creating one, so a new field or a recolour
//! can be checked in pixels right away.
//!
//! The group panel is given an empty icon table on purpose: offscreen has no
//! shell icons, which exercises the first-letter fallback.
//!
//! Frosted shots inject a synthetic backdrop through `set_frost`, the same entry
//! the CPU path uses, so the glass sub-surfaces are exercised for real instead of
//! falling back to their flat fill.

#[path = "common/bmp.rs"]
mod bmp;

use nooksill_core::config::{Config, Key};
use nooksill_core::item::ItemKind;
use nooksill_core::note::NoteBook;
use nooksill_gpu::edit_win::{self, EditField, EditRequest};
use nooksill_gpu::frame::FrameRenderer;
use nooksill_gpu::frost::Backdrop;
use nooksill_gpu::gpu::Gpu;
use nooksill_gpu::group_win::{self, GroupKid};
use nooksill_gpu::{calendar_win, note_win, resmon_win};
use nooksill_platform::SysInfo;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nooksill_core::i18n::configure("", nooksill_platform::locale::ui_language_id());
    let mut args = std::env::args().skip(1);
    let dir = args.next().unwrap_or_else(|| "scratch".to_owned());
    // `scratch/` is a throwaway output directory and may have been cleaned.
    std::fs::create_dir_all(&dir)?;
    let dark = args.next().as_deref() != Some("light");
    let ppp = 1.25_f32;
    // Publish an accent before the first shot. Without this the panels fall
    // back to egui's own selection colour, and a themed render cannot be told
    // apart from an unthemed one. Optional third arg is RRGGBB.
    let mut base = Config::default();
    if let Some(hex) = args.next().as_deref() {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            let rgb = nooksill_core::color::argb(
                255,
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            );
            base.apply_i32(
                Key::UI_ACCENT,
                nooksill_core::color::to_colorref(rgb) as i32,
            );
        }
    }
    nooksill_gpu::panel_style::sync_prefs(&base);
    nooksill_gpu::panel_style::sync_accent(&base, 0);
    let gpu = Gpu::new("")?;

    // Resource monitor: every row type in the shipped order, so labels,
    // values, bar widths and row spacing can be checked in pixels.
    let res_order = nooksill_core::resource::ResKind::DEFAULT_ORDER.to_vec();
    let info = SysInfo {
        cpu_percent: 42,
        mem_percent: 73,
        disk_percent: 18,
        mem_used_mb: 6144,
        mem_total_mb: 8192,
        disk_free_gb: 120,
        disk_total_gb: 512,
        net_rx_kbps: 520,
        net_tx_kbps: 88,
        process_count: 214,
        uptime_secs: 3 * 86400 + 5 * 3600,
        gpu_percent: Some(35),
        cpu_temp_c: Some(58),
    };
    let res_h = resmon_win::logical_height(&res_order);
    shot(
        &gpu,
        &format!("{dir}/panel_resource.bmp"),
        (resmon_win::PANEL_W, res_h),
        ppp,
        dark,
        false,
        |ui, bd| resmon_win::paint_preview(ui, dark, bd, info, &res_order),
    )?;
    // The progress tracks are the only recessed surface here, so they carry the
    // glass instead of a card.
    shot(
        &gpu,
        &format!("{dir}/panel_resource_frosted.bmp"),
        (resmon_win::PANEL_W, res_h),
        ppp,
        dark,
        true,
        |ui, bd| resmon_win::paint_preview(ui, dark, bd, info, &res_order),
    )?;

    // Control center: six tiles after the mute/energy removal, plus the
    // volume strip whose speaker icon now toggles mute.
    let cc_tiles = nooksill_core::control::tiles(true, false);
    let (cc_w, cc_h) = nooksill_gpu::cc_win::logical_size(cc_tiles.len());
    let cc_toggles = nooksill_gpu::cc_win::Toggles {
        wifi: Some(nooksill_platform::radio::WifiState {
            on: true,
            ssid: Some("NookSill 5G".to_owned()),
            signal: Some(82),
        }),
        bt_on: Some(true),
        location_on: Some(false),
    };
    shot(
        &gpu,
        &format!("{dir}/panel_control.bmp"),
        (cc_w, cc_h),
        ppp,
        dark,
        false,
        |ui, bd| {
            nooksill_gpu::cc_win::paint_preview(
                ui,
                dark,
                bd,
                &cc_tiles,
                60,
                false,
                nooksill_platform::audio::Battery::read(),
                Some(60),
                &cc_toggles,
            )
        },
    )?;
    // Off tiles turn to glass; the on tile mixes the accent over the same glass.
    shot(
        &gpu,
        &format!("{dir}/panel_control_frosted.bmp"),
        (cc_w, cc_h),
        ppp,
        dark,
        true,
        |ui, bd| {
            nooksill_gpu::cc_win::paint_preview(
                ui,
                dark,
                bd,
                &cc_tiles,
                60,
                false,
                nooksill_platform::audio::Battery::read(),
                Some(60),
                &cc_toggles,
            )
        },
    )?;

    // Same panel with no DDC/CI: the brightness row stays and greys out.
    shot(
        &gpu,
        &format!("{dir}/panel_control_no_ddc.bmp"),
        (cc_w, cc_h),
        ppp,
        dark,
        false,
        |ui, bd| {
            nooksill_gpu::cc_win::paint_preview(
                ui,
                dark,
                bd,
                &cc_tiles,
                60,
                false,
                nooksill_platform::audio::Battery::read(),
                None,
                &cc_toggles,
            )
        },
    )?;

    // Calendar: today is the 18th, the selected day is moved to the 22nd and
    // cell 24 is hovered, so the accent-mixed today disc and both glass discs
    // show.
    let (cal_w, cal_h) = calendar_win::SIZE;
    let day = (2026, 11, 18);
    shot(
        &gpu,
        &format!("{dir}/panel_calendar.bmp"),
        (cal_w, cal_h),
        ppp,
        dark,
        false,
        |ui, bd| calendar_win::paint_preview(ui, dark, bd, day, Some(24)),
    )?;
    shot(
        &gpu,
        &format!("{dir}/panel_calendar_frosted.bmp"),
        (cal_w, cal_h),
        ppp,
        dark,
        true,
        |ui, bd| calendar_win::paint_preview(ui, dark, bd, day, Some(24)),
    )?;

    // Group panel: five kids over two rows, the second hovered so the remove
    // and reorder buttons show. Mixed `ItemKind`s check that the glyph follows
    // the kind rather than falling back to the first letter.
    let kinds = [
        ItemKind::File,
        ItemKind::Folder,
        ItemKind::Url,
        ItemKind::Group,
        ItemKind::Trash,
    ];
    let kids: Vec<GroupKid> = ["记事本", "VS Code", "GitHub", "终端", "画图"]
        .iter()
        .enumerate()
        .map(|(i, name)| GroupKid {
            name: (*name).to_owned(),
            path: format!(r"C:\app{i}.exe"),
            kind: kinds[i],
            running: i == 1,
            role: nooksill_gpu::group_win::KidRole::Normal,
        })
        .collect();
    let (gw, gh) = group_win::logical_size(kids.len(), &group_win::FanSpec::default());
    shot(
        &gpu,
        &format!("{dir}/panel_group.bmp"),
        (gw, gh),
        ppp,
        dark,
        false,
        |ui, bd| group_win::paint_preview(ui, dark, bd, "开发工具", &kids, Some(1)),
    )?;

    // Note panel: seven notes over two pages, the first hovered.
    let mut book = NoteBook::default();
    for (t, b) in [
        ("购物清单", "牛奶\n面包\n鸡蛋"),
        ("周会要点", "先把门禁跑绿，再谈渲染"),
        ("读书笔记", "第七章：生命周期与型变"),
        ("待确认", "托盘菜单在 150% DPI 下会不会跑出屏幕"),
        ("地址", "北京市海淀区"),
        ("临时", "随手记的"),
        ("第七条", "用来验证分页"),
    ] {
        book.add(t, b).expect("测试数据量没到上限");
    }
    let (nw, nh) = note_win::SIZE;
    shot(
        &gpu,
        &format!("{dir}/panel_notes.bmp"),
        (nw, nh),
        ppp,
        dark,
        false,
        |ui, bd| note_win::paint_preview(ui, dark, bd, &book, 0, Some(0)),
    )?;

    // Empty state: an empty list must still paint, not panic.
    shot(
        &gpu,
        &format!("{dir}/panel_notes_empty.bmp"),
        (nw, nh),
        ppp,
        dark,
        false,
        |ui, bd| note_win::paint_preview(ui, dark, bd, &NoteBook::default(), 0, None),
    )?;

    // Edit dialog with a multiline field: the shot shows whether the height,
    // the text clipping and the buttons actually fit.
    let req = EditRequest {
        title: "速记".to_owned(),
        fields: vec![
            EditField {
                label: "标题".into(),
                value: "周会要点".into(),
                hint: "留空则取正文第一行".into(),
                multiline: false,
            },
            EditField {
                label: "正文".into(),
                value: "先把门禁跑绿，再谈渲染。\n第二行：中文输入法组合串要能看见。".into(),
                hint: "想写什么就写什么，回车换行".into(),
                multiline: true,
            },
        ],
        ok_label: "保存".into(),
    };
    let values: Vec<String> = req.fields.iter().map(|f| f.value.clone()).collect();
    let (ew, eh) = edit_win::logical_size(&req.fields);
    shot(
        &gpu,
        &format!("{dir}/panel_edit.bmp"),
        (ew, eh),
        ppp,
        dark,
        false,
        |ui, _| edit_win::paint_preview(ui, &req, &values, dark, false),
    )?;

    // Same paint functions with a translucent tint so the background shows.
    shot(
        &gpu,
        &format!("{dir}/panel_notes_frosted.bmp"),
        (nw, nh),
        ppp,
        dark,
        true,
        |ui, bd| note_win::paint_preview(ui, dark, bd, &book, 0, Some(0)),
    )?;
    shot(
        &gpu,
        &format!("{dir}/panel_group_frosted.bmp"),
        (gw, gh),
        ppp,
        dark,
        true,
        |ui, bd| group_win::paint_preview(ui, dark, bd, "开发工具", &kids, Some(1)),
    )?;

    // Non-default opacity and overlay, to prove the config reaches the painter.
    let mut cfg = Config::default();
    cfg.apply_i32(Key::PANEL_OPACITY, 45);
    cfg.apply_i32(Key::PANEL_OVERLAY, 70);
    nooksill_gpu::panel_style::sync_prefs(&cfg);
    nooksill_gpu::panel_style::sync_accent(&cfg, 0);
    shot(
        &gpu,
        &format!("{dir}/panel_notes_custom.bmp"),
        (nw, nh),
        ppp,
        dark,
        false,
        |ui, bd| note_win::paint_preview(ui, dark, bd, &book, 0, Some(0)),
    )?;
    // One shot per published material: a mode that silently paints the default
    // is exactly the regression these offscreen renders exist to catch.
    for (code, name) in [(0, "follow"), (1, "solid"), (2, "gradient"), (3, "frost")] {
        let mut cfg = Config::default();
        cfg.apply_i32(Key::PANEL_BG, code);
        nooksill_gpu::panel_style::sync_prefs(&cfg);
        nooksill_gpu::panel_style::sync_accent(&cfg, 0);
        let on = code == 0 || code == 3;
        shot(
            &gpu,
            &format!("{dir}/panel_notes_{name}.bmp"),
            (nw, nh),
            ppp,
            dark,
            on,
            |ui, bd| note_win::paint_preview(ui, dark, bd, &book, 0, Some(0)),
        )?;
    }
    nooksill_gpu::panel_style::sync_prefs(&Config::default());
    nooksill_gpu::panel_style::sync_accent(&Config::default(), 0);

    // `PanelBg` is a compatibility key: all panels now share the one material
    // published by `BgMode`, so solid and gradient must agree. Frosted must
    // still change the frame, or the shared backdrop stopped reaching panels.
    let solid = std::fs::read(format!("{dir}/panel_notes_solid.bmp"))?;
    let gradient = std::fs::read(format!("{dir}/panel_notes_gradient.bmp"))?;
    let frost = std::fs::read(format!("{dir}/panel_notes_frost.bmp"))?;
    assert_eq!(solid, gradient, "PanelBg must not fork the material");
    assert_ne!(solid, frost, "frost material is a no-op");
    println!("material pixel check: solid / gradient agree, frost differs");

    // The glass sub-surfaces must change pixels too, not just the frame wash:
    // a tile that quietly kept its flat fill would pass the check above.
    for name in ["control", "calendar", "resource"] {
        let flat = std::fs::read(format!("{dir}/panel_{name}.bmp"))?;
        let glass = std::fs::read(format!("{dir}/panel_{name}_frosted.bmp"))?;
        assert_ne!(flat, glass, "{name} glass sub-surfaces are a no-op");
    }
    println!("glass pixel check: control / calendar / resource sub-surfaces differ");
    Ok(())
}

/// Stand-in for the blurred desktop: smooth colour fields, so a glass slice
/// differs by position and the edge has something to refract.
///
/// Already smooth on purpose - `set_frost` takes the convolution output, and
/// blurring this again would flatten the very gradient the check relies on.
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

fn shot(
    gpu: &Gpu,
    path: &str,
    size: (f32, f32),
    ppp: f32,
    dark: bool,
    frost: bool,
    mut draw: impl FnMut(&mut egui::Ui, Option<Backdrop>),
) -> Result<(), Box<dyn std::error::Error>> {
    let (lw, lh) = size;
    let w = (lw * ppp).ceil() as u32;
    let h = (lh * ppp).ceil() as u32;
    let mut frame = FrameRenderer::new(gpu, w, h, ppp)?;
    if frost {
        frame.set_frost(backdrop_image(w, h));
        frame.set_frost_whole_window(true);
        frame.set_frost_corner(18.0);
    }
    let backdrop = frame.frost_backdrop();
    let (rgba, _) = frame.render_rgba(gpu, raw_input(w, h, ppp), |ui| draw(ui, backdrop))?;
    let bg = if dark { [18, 19, 23] } else { [238, 239, 243] };
    bmp::write_bmp(path, w, h, &rgba, move |_, _| bg)?;
    println!("已写出 {path}（{w}×{h}）");
    Ok(())
}

fn raw_input(w: u32, h: u32, ppp: f32) -> egui::RawInput {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w as f32 / ppp, h as f32 / ppp),
        )),
        time: Some(10.0),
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
