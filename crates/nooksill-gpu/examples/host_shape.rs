//! Does the frost stay inside the shape the content actually covers?
//!
//! Run: cargo run --release -p nooksill-gpu --example host_shape -- D:/work/MiniDock-rs/scratch/shape
//!
//! The earlier probes drew a panel that fills almost the whole window, so a
//! backdrop leaking into the clear margin looked like part of the panel. The
//! dock is the opposite case: its window carries a reflection strip and wide
//! margins, and the bar is a small part of it. Two shapes are measured here so
//! the difference is visible rather than argued.
//!
//! Per mode, against a baseline grabbed before the probe existed:
//!   clear_diff / leak_px -- pixels the content leaves at alpha 0. These must
//!                           stay identical to the desktop behind: any drift
//!                           is the material painting outside its shape.
//!   bar_diff             -- pixels the content covers opaquely, which must
//!                           change, or nothing was drawn at all.
//!
//! Then a temporal pass: same frame, presented once, grabbed repeatedly. A
//! stable compositor gives ~0 between grabs; anything else is flicker.

#[path = "common/panel.rs"]
mod panel;
#[path = "host_shape/shapes.rs"]
mod shapes;

use shapes::{dock_clip, drawn, fill_dock, fill_dock_tint, to_rgba};

use std::time::{Duration, Instant};

use nooksill_gpu::frost::{self, Mode};
use nooksill_gpu::present::{hit, Clip, LayeredPresenter};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetWindowRect, PeekMessageW, RegisterClassW,
    SetWindowPos, ShowWindow, TranslateMessage, HWND_TOP, MSG, PM_REMOVE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const W: i32 = 720;
const H: i32 = 300;
const X: i32 = 240;
const Y: i32 = 220;

/// A pixel counts as leaked only past the noise floor of a desktop grab.
const LEAK_STEP: u8 = 8;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/shape".to_owned());
    std::fs::create_dir_all(&out)?;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let paper = make_window(
        "NookShapePaper",
        paper_proc,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
    )?;
    unsafe {
        let _ = ShowWindow(paper, SW_SHOWNOACTIVATE);
    }
    pump(Duration::from_millis(140));
    let base = grab_rect(X, Y, W, H).expect("baseline");

    let probe = make_window(
        "NookShapeProbe",
        probe_proc,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
    )?;
    unsafe {
        let _ = ShowWindow(probe, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            probe,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    pump(Duration::from_millis(140));

    for (shape, fill, clip) in [
        (
            "panel",
            panel::fill_panel as fn(&mut [u8], i32, i32),
            Clip {
                x: 24.0,
                y: 24.0,
                w: (W - 48) as f32,
                h: (H - 48) as f32,
                radius: 18.0,
            },
        ),
        (
            "dock",
            fill_dock,
            Clip {
                x: 40.0,
                y: 16.0,
                w: (W - 80) as f32,
                h: 120.0,
                radius: 22.0,
            },
        ),
    ] {
        let bgra = drawn(fill);
        let alpha: Vec<u8> = bgra.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let clear = alpha.iter().filter(|a| **a == 0).count();
        println!(
            "\n== {shape}: {} clear px of {} ({:.1}%) ==",
            clear,
            alpha.len(),
            clear as f64 * 100.0 / alpha.len() as f64
        );
        let rgba = to_rgba(&bgra);
        let mut pres = LayeredPresenter::new(W, H)?;
        pres.set_material_clip(&[clip]);
        pres.upload_rgba_strided(&rgba, (W * 4) as usize);

        for (label, mode) in [
            ("capture", Mode::Capture),
            ("alpha", Mode::RedirectionAlpha),
            ("host", Mode::HostBackdrop),
        ] {
            frost::set_mode(mode);
            pres.present(probe, X, Y)?;
            settle();
            let shot = grab_rect(X, Y, W, H).expect("shot");
            let (cd, leak) = clear_stats(&base, &shot, &alpha);
            println!(
                "{label:8} clear_diff={cd:6.2} leak_px={leak:7} ({:5.1}% of clear)  bar_diff={:6.2}",
                leak as f64 * 100.0 / clear.max(1) as f64,
                bar_diff(&base, &shot, &alpha),
            );
            let _ = std::fs::write(format!("{out}/{shape}_{label}.raw"), &shot);
        }

        // Temporal pass per mode: one present, then repeated grabs. Nothing is
        // re-uploaded, so any variation comes from the presentation path.
        for (label, mode) in [
            ("capture", Mode::Capture),
            ("alpha", Mode::RedirectionAlpha),
            ("host", Mode::HostBackdrop),
        ] {
            frost::set_mode(mode);
            pres.present(probe, X, Y)?;
            settle();
            let mut prev = grab_rect(X, Y, W, H).expect("first");
            let (mut worst, mut total, mut n) = (0.0f64, 0.0f64, 0u32);
            for _ in 0..12 {
                settle();
                let now = grab_rect(X, Y, W, H).expect("frame");
                let d = mean_diff(&prev, &now);
                worst = worst.max(d);
                total += d;
                n += 1;
                prev = now;
            }
            println!(
                "idle {label:8} frame-to-frame mean={:.3} max={worst:.3}",
                total / n as f64
            );
        }
        hit::clear(probe);
    }

    // Changing content is the case the dock actually runs: hover, zoom and the
    // clock all repaint. Alternate two frames whose icon colour differs, then
    // read that pixel back off the desktop. A grab showing the previous colour
    // is a stale present, which is what flicker looks like from outside.
    // Positive control for the multi-rect path the dock uses: a second clip
    // placed in a clear margin must add exactly its own area of material. If
    // only the first clip were honoured this would stay at zero.
    println!("\n== two clips: bar + a 200x60 card in the clear margin ==");
    let rgba = to_rgba(&drawn(fill_dock));
    let alpha: Vec<u8> = rgba.iter().skip(3).step_by(4).copied().collect();
    let clear = alpha.iter().filter(|a| **a == 0).count();
    frost::set_mode(Mode::HostBackdrop);
    let card = Clip {
        x: 40.0,
        y: 210.0,
        w: 200.0,
        h: 60.0,
        radius: 0.0,
    };
    for (label, clips) in [
        ("bar only", vec![dock_clip()]),
        ("bar+card", vec![dock_clip(), card]),
    ] {
        let mut pres = LayeredPresenter::new(W, H)?;
        pres.set_material_clip(&clips);
        pres.upload_rgba_strided(&rgba, (W * 4) as usize);
        pres.present(probe, X, Y)?;
        settle();
        let shot = grab_rect(X, Y, W, H).expect("shot");
        let (cd, leak) = clear_stats(&base, &shot, &alpha);
        println!(
            "{label:9} clear_diff={cd:6.2} leak_px={leak:7} ({:5.1}% of clear)",
            leak as f64 * 100.0 / clear.max(1) as f64,
        );
        hit::clear(probe);
    }

    println!("\n== changing content (dock shape) ==");
    let a = drawn(|b, w, h| fill_dock_tint(b, w, h, [90, 150, 240]));
    let b = drawn(|b, w, h| fill_dock_tint(b, w, h, [240, 150, 60]));
    let (ra, rb) = (to_rgba(&a), to_rgba(&b));
    for (label, mode) in [
        ("capture", Mode::Capture),
        ("alpha", Mode::RedirectionAlpha),
        ("host", Mode::HostBackdrop),
    ] {
        frost::set_mode(mode);
        let mut pres = LayeredPresenter::new(W, H)?;
        pres.set_material_clip(&[dock_clip()]);
        let (mut stale, mut blank, mut other) = (0u32, 0u32, 0u32);
        for i in 0..24 {
            let want_a = i % 2 == 0;
            let frame = if want_a { &ra } else { &rb };
            pres.upload_rgba_strided(frame, (W * 4) as usize);
            pres.present(probe, X, Y)?;
            settle();
            let shot = grab_rect(X, Y, W, H).expect("shot");
            match classify(&shot, &base) {
                State::A if want_a => {}
                State::B if !want_a => {}
                State::A | State::B => stale += 1,
                State::Blank => blank += 1,
                State::Other => other += 1,
            }
        }
        println!("{label:8} stale={stale:2}/24 blank={blank:2} other={other:2}");
        hit::clear(probe);
    }

    // Rebuild pass: hiding a window releases its presenter and a resize builds
    // a new one, so the tree is torn down and re-attached in production too.
    println!("\n== presenter rebuilt every frame (dock shape) ==");
    for (label, mode) in [
        ("capture", Mode::Capture),
        ("alpha", Mode::RedirectionAlpha),
        ("host", Mode::HostBackdrop),
    ] {
        frost::set_mode(mode);
        let (mut stale, mut blank, mut other) = (0u32, 0u32, 0u32);
        for i in 0..12 {
            let want_a = i % 2 == 0;
            let frame = if want_a { &ra } else { &rb };
            let mut pres = LayeredPresenter::new(W, H)?;
            pres.set_material_clip(&[dock_clip()]);
            pres.upload_rgba_strided(frame, (W * 4) as usize);
            pres.present(probe, X, Y)?;
            settle();
            let shot = grab_rect(X, Y, W, H).expect("shot");
            match classify(&shot, &base) {
                State::A if want_a => {}
                State::B if !want_a => {}
                State::A | State::B => stale += 1,
                State::Blank => blank += 1,
                State::Other => other += 1,
            }
        }
        println!("{label:8} stale={stale:2}/12 blank={blank:2} other={other:2}");
        hit::clear(probe);
    }

    // Real cadence: the passes above wait ~80 ms per frame, which is long enough
    // to hide a one-composition lag. Here the only wait is a single DwmFlush,
    // so a surface that has not reached the compositor yet shows up as stale.
    println!("\n== tight cadence (dock shape), sequence A=blue B=orange ==");
    for flushes in [1u32, 2, 3] {
        for (label, mode) in [
            ("capture", Mode::Capture),
            ("alpha", Mode::RedirectionAlpha),
            ("host", Mode::HostBackdrop),
        ] {
            frost::set_mode(mode);
            let mut pres = LayeredPresenter::new(W, H)?;
            pres.set_material_clip(&[dock_clip()]);
            let (mut stale, mut blank, mut other) = (0u32, 0u32, 0u32);
            let mut seq = String::new();
            for i in 0..40 {
                let want_a = i % 2 == 0;
                let frame = if want_a { &ra } else { &rb };
                pres.upload_rgba_strided(frame, (W * 4) as usize);
                pres.present(probe, X, Y)?;
                // The compositor commits through the DispatcherQueue created on
                // this thread, so a pass that never pumps starves it and shows
                // one frozen frame forever. Pump briefly, then wait one tick.
                pump(Duration::from_millis(3));
                for _ in 0..flushes {
                    unsafe {
                        let _ = DwmFlush();
                    }
                }
                let shot = grab_rect(X, Y, W, H).expect("shot");
                match classify(&shot, &base) {
                    State::A if want_a => seq.push('a'),
                    State::B if !want_a => seq.push('b'),
                    State::A => {
                        stale += 1;
                        seq.push('A');
                    }
                    State::B => {
                        stale += 1;
                        seq.push('B');
                    }
                    State::Blank => {
                        blank += 1;
                        seq.push('_');
                    }
                    State::Other => {
                        other += 1;
                        seq.push('?');
                    }
                }
            }
            println!(
                "{label:8} flush={flushes} stale={stale:2}/40 blank={blank:2} other={other:2}  {seq}"
            );
            hit::clear(probe);
        }
    }
    Ok(())
}

enum State {
    A,
    B,
    Blank,
    Other,
}

/// Read the first icon square, which the content draws fully opaque, so its
/// colour identifies the frame without depending on the backdrop behind it.
fn classify(shot: &[u8], base: &[u8]) -> State {
    let i = ((56 * W + 74) * 4) as usize;
    let px = [shot[i], shot[i + 1], shot[i + 2]];
    let near = |c: [u8; 3]| px.iter().zip(c).all(|(x, y)| x.abs_diff(y) <= 6);
    if near([90, 150, 240]) {
        State::A
    } else if near([240, 150, 60]) {
        State::B
    } else if near([base[i], base[i + 1], base[i + 2]]) {
        State::Blank
    } else {
        State::Other
    }
}

/// Mean drift and leaked-pixel count over the pixels the content leaves clear.
fn clear_stats(base: &[u8], shot: &[u8], alpha: &[u8]) -> (f64, usize) {
    let (mut sum, mut n, mut leak) = (0u64, 0u64, 0usize);
    for ((a, b), al) in base
        .as_chunks::<4>()
        .0
        .iter()
        .zip(shot.as_chunks::<4>().0)
        .zip(alpha)
    {
        if *al != 0 {
            continue;
        }
        let mut step = 0u8;
        for c in 0..3 {
            let d = a[c].abs_diff(b[c]);
            step = step.max(d);
            sum += d as u64;
            n += 1;
        }
        if step > LEAK_STEP {
            leak += 1;
        }
    }
    (sum as f64 / n.max(1) as f64, leak)
}

fn bar_diff(base: &[u8], shot: &[u8], alpha: &[u8]) -> f64 {
    let (mut sum, mut n) = (0u64, 0u64);
    for ((a, b), al) in base
        .as_chunks::<4>()
        .0
        .iter()
        .zip(shot.as_chunks::<4>().0)
        .zip(alpha)
    {
        if *al < 200 {
            continue;
        }
        for c in 0..3 {
            sum += a[c].abs_diff(b[c]) as u64;
            n += 1;
        }
    }
    sum as f64 / n.max(1) as f64
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return f64::NAN;
    }
    let (mut sum, mut n) = (0u64, 0u64);
    for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for c in 0..3 {
            sum += x[c].abs_diff(y[c]) as u64;
            n += 1;
        }
    }
    sum as f64 / n as f64
}

fn settle() {
    pump(Duration::from_millis(50));
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
    pump(Duration::from_millis(30));
}

fn pump(for_: Duration) {
    let end = Instant::now() + for_;
    while Instant::now() < end {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// RGBA with alpha forced opaque, read straight off the composited desktop.
fn grab_rect(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(None);
        if screen.0.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok();
        let mut out = Vec::new();
        if ok {
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let mut info = BITMAPINFO {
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
            let lines = GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            if lines == h {
                out.reserve(bgra.len());
                for px in bgra.as_chunks::<4>().0 {
                    out.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        (!out.is_empty()).then_some(out)
    }
}

fn make_window(
    class: &str,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    ex: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
) -> Result<HWND, Box<dyn std::error::Error>> {
    let wide: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            hInstance: instance.into(),
            lpfnWndProc: Some(proc),
            lpszClassName: windows::core::PCWSTR(wide.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
        Ok(CreateWindowExW(
            ex,
            windows::core::PCWSTR(wide.as_ptr()),
            w!("host-shape"),
            WS_POPUP,
            X,
            Y,
            W,
            H,
            None,
            None,
            Some(instance.into()),
            None,
        )?)
    }
}

unsafe extern "system" fn paper_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == 0x000F {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rc);
            panel::blit_dib(
                hdc,
                rc.right - rc.left,
                rc.bottom - rc.top,
                panel::fill_checker,
            );
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

unsafe extern "system" fn probe_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(answer) = hit::nchittest(hwnd, msg, lp) {
        return answer;
    }
    match msg {
        0x0014 => LRESULT(1),
        0x000F => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
