//! Real settings window, real message loop, real present - frame pacing probe.
//!
//! ```text
//! cargo run --release -p nooksill-gpu --example settings_live --
//!     [seconds] [frost|flat] [page] [scale%] [frost-mode 0|1|2]
//! ```
//!
//! `scroll_bench` renders offscreen and drives its own loop, so it can only
//! answer "what does a frame cost". It cannot see the thing that actually
//! decides when the next frame happens: the wait between rounds. This hosts the
//! shipped `SettingsWindow` on its own HWND and reproduces the settings half of
//! the dock loop verbatim - `due()` gates the render, `repaint_in()` bounds the
//! wait, `has_pending_repaint()` raises the timer to 1 ms, and the wait itself is
//! the same `MsgWaitForMultipleObjectsEx`.
//!
//! What is measured is the interval BETWEEN renders, not the render cost. A
//! stutter is an interval that jumps to 2x or 3x the refresh period while the
//! content is still moving; a cheap frame that arrives late still looks broken.
//!
//! The dock is deliberately absent. That makes this the EASY case: no bar frame
//! can interleave. If the pacing is already uneven here, the cause is in the
//! settings window itself; if it is clean here and rough in the real app, the
//! bar sharing the thread is implicated.
//!
//! Wheel events are posted as real `WM_MOUSEWHEEL` so they travel the shipped
//! input path. Feeding stops after a third of the run: egui keeps easing for a
//! while afterwards, and that coast is where a repaint deadline nobody honours
//! would show up.
//!
//! The window is visible and takes focus for the duration. Run it in release;
//! debug frame costs are several times higher and would mask the pacing.

use std::time::{Duration, Instant};

use nooksill_core::config::{Config, Key};
use nooksill_gpu::gpu::Gpu;
use nooksill_gpu::settings_win::{SettingsWindow, CLASS_NAME, LOGICAL_SIZE};
use nooksill_settings::{Page, SettingsState};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GetWindowRect, GetWindowThreadProcessId,
    MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, TranslateMessage, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_MOUSEWHEEL, WM_QUIT,
};

/// Wheel notch in the units `WM_MOUSEWHEEL` carries.
const NOTCH: i32 = 120;
/// An interval longer than this missed at least one 60 Hz refresh.
const LATE_MS: f64 = 25.0;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nooksill_core::i18n::configure("", nooksill_platform::locale::ui_language_id());
    let mut args = std::env::args().skip(1);
    let secs: f64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(6.0);
    let mode = args.next().unwrap_or_else(|| "frost".to_owned());
    let frost = mode != "flat";
    let page = args
        .next()
        .and_then(|name| {
            Page::ALL
                .into_iter()
                .find(|p| p.title() == name || format!("{p:?}") == name)
        })
        .unwrap_or(Page::Appearance);
    let ppp = args
        .next()
        .and_then(|a| a.parse::<f32>().ok())
        .map_or(1.75, |v| (v / 100.0).clamp(0.8, 3.0));

    let gpu = Gpu::new("")?;
    let mut cfg = Config::defaults();
    // The shipped window reads the blur radius straight from config, so the
    // probe must set the same value the user runs with.
    cfg.apply_i32(Key::Blur, 14);
    // Fifth argument picks the frost implementation, so the same scroll can be
    // timed on the layered path and on the non-layered one.
    let impl_code: i32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    cfg.apply_i32(Key::FROST_MODE, impl_code);
    nooksill_gpu::frost::set_mode(nooksill_gpu::frost::Mode::from_code(impl_code));
    let state = SettingsState {
        page,
        config_dir: r"C:\Users\you\AppData\Roaming\NookSill".to_owned(),
        monitors: vec!["DISPLAY1  1920x1080".to_owned()],
        adapters: vec!["AMD Radeon(TM) 610M".to_owned()],
        active_adapter: "AMD Radeon(TM) 610M".to_owned(),
        ..SettingsState::default()
    };
    let mut sw = SettingsWindow::new(&gpu, state, ppp)?;
    sw.ctx().set_theme(egui::Theme::Dark);
    let spec = frost.then_some(nooksill_gpu::frost::Spec {
        radius: glass_backdrop::blur::clamp_radius(cfg.get_i32(Key::Blur).max(0) as u32),
        corner_pt: 20.0,
    });
    sw.show(spec);

    let class: Vec<u16> = CLASS_NAME.encode_utf16().chain([0]).collect();
    // The user's own dock may already have a settings window open under the
    // same class name. Posting wheel events to that one would drive their UI,
    // so only a window owned by this process is acceptable.
    let mine = std::process::id();
    let mut found = None;
    let mut prev = None;
    loop {
        let Ok(h) = (unsafe { FindWindowExW(None, prev, PCWSTR(class.as_ptr()), PCWSTR::null()) })
        else {
            break;
        };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == mine {
            found = Some(h);
            break;
        }
        prev = Some(h);
    }
    let hwnd = found.ok_or("no settings window owned by this process")?;
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc)? };
    // Over the scrolling cards, below the static live preview.
    let px = rc.left + (LOGICAL_SIZE.0 * 0.65 * ppp) as i32;
    let py = rc.top + (LOGICAL_SIZE.1 * 0.75 * ppp) as i32;
    let lparam = LPARAM(((py as u32 & 0xFFFF) << 16 | (px as u32 & 0xFFFF)) as isize);

    let start = Instant::now();
    let feed_until = Duration::from_secs_f64(secs / 3.0);
    let run_for = Duration::from_secs_f64(secs);
    let mut stamps: Vec<(Duration, f64)> = Vec::new();
    let mut last: Option<Instant> = None;
    let mut next_wheel = Instant::now();
    let mut raised = false;
    let mut dir = NOTCH;

    while start.elapsed() < run_for {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if start.elapsed() < feed_until && Instant::now() >= next_wheel {
            // Reverse halfway so the run covers both directions.
            if start.elapsed() > feed_until / 2 {
                dir = -NOTCH;
            }
            let wparam = WPARAM(((dir as u32) << 16) as usize);
            unsafe { PostMessageW(Some(hwnd), WM_MOUSEWHEEL, wparam, lparam)? };
            next_wheel = Instant::now() + Duration::from_millis(16);
        }

        if sw.due() {
            let t = Instant::now();
            let gap = last.map_or(0.0, |p| t.duration_since(p).as_secs_f64() * 1000.0);
            sw.render(&gpu, &mut cfg)?;
            stamps.push((start.elapsed(), gap));
            last = Some(t);
        }

        let want = sw.has_pending_repaint();
        if want != raised {
            unsafe {
                if want {
                    windows::Win32::Media::timeBeginPeriod(1);
                } else {
                    windows::Win32::Media::timeEndPeriod(1);
                }
            }
            raised = want;
        }
        let timeout = sw
            .repaint_in()
            .map_or(100, |d| d.as_millis().clamp(1, 100) as u32);
        unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    if raised {
        unsafe { windows::Win32::Media::timeEndPeriod(1) };
    }
    sw.hide();

    report(&mode, page, ppp, &stamps, feed_until);
    Ok(())
}

fn report(mode: &str, page: Page, ppp: f32, stamps: &[(Duration, f64)], feed: Duration) {
    println!("{mode} / {page:?} @ {ppp} / {} frames", stamps.len());
    println!("feeding stops at {:.0} ms\n", feed.as_secs_f64() * 1000.0);
    println!("{:>9} {:>10}  phase", "t_ms", "gap_ms");
    for (t, gap) in stamps.iter().take(70) {
        let phase = if *t < feed { "feed" } else { "coast" };
        let mark = if *gap > LATE_MS { "  <- late" } else { "" };
        println!(
            "{:>9.0} {:>10.2}  {phase}{mark}",
            t.as_secs_f64() * 1000.0,
            gap
        );
    }
    for (label, sel) in [("feed", true), ("coast", false), ("all", true)] {
        let mut v: Vec<f64> = stamps
            .iter()
            .filter(|(t, _)| label == "all" || (*t < feed) == sel)
            .map(|(_, g)| *g)
            .filter(|g| *g > 0.0)
            .collect();
        if v.is_empty() {
            continue;
        }
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[(((v.len() - 1) as f64) * q).round() as usize];
        let late = v.iter().filter(|g| **g > LATE_MS).count();
        println!(
            "\n{label:<6} n={:<4} min {:>6.2}  p50 {:>6.2}  p95 {:>6.2}  max {:>6.2}  late(>{LATE_MS}ms) {late}",
            v.len(),
            v[0],
            at(0.5),
            at(0.95),
            v[v.len() - 1]
        );
    }
}
