//! Does the shipped mode-1 present path really carry alpha and click-through?
//!
//! Run: cargo run --release -p nooksill-gpu --example alpha_present -- D:/work/MiniDock-rs/scratch/alpha
//!
//! The earlier spike blitted inside `WM_PAINT` with `BeginPaint`'s DC. The
//! production presenter blits outside it with `GetDC(hwnd)`, which is a
//! different DC, so "alpha worked in the spike" does not settle it. This drives
//! the real `LayeredPresenter`, the real `frost::set_mode` and the real
//! `present::hit::nchittest`, and reads the result off the composited desktop.
//!
//! Per mode: `diff`/`edge` against a baseline grabbed before the probe existed,
//! the luma spread (0 means a flat fill, i.e. alpha was ignored), and
//! `WindowFromPoint` at three points -- centre must hit the probe, the clear
//! corner and the clear margin must fall through to the paper behind.

#[path = "common/panel.rs"]
mod panel;

use std::time::{Duration, Instant};

use nooksill_gpu::frost::{self, Mode};
use nooksill_gpu::present::{hit, LayeredPresenter};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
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
    SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, HWND_TOP, MSG, PM_REMOVE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const W: i32 = 560;
const H: i32 = 380;
const X: i32 = 240;
const Y: i32 = 220;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/alpha".to_owned());
    std::fs::create_dir_all(&out)?;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let paper = make_window(
        "NookAlphaPaper",
        paper_proc,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
    )?;
    unsafe {
        let _ = ShowWindow(paper, SW_SHOWNOACTIVATE);
    }
    pump(Duration::from_millis(120));
    let base = grab_rect(X, Y, W, H).expect("baseline");
    println!("baseline edge={:.2}", edge(&base));

    // Created layered, exactly like every production window: the presenter is
    // what removes the flag, not the constructor.
    let probe = make_window(
        "NookAlphaProbe",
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
    pump(Duration::from_millis(120));

    let rgba = panel_rgba(W, H);
    let mut pres = LayeredPresenter::new(W, H)?;
    pres.upload_rgba_strided(&rgba, (W * 4) as usize);

    for (label, mode) in [
        ("capture", Mode::Capture),
        ("alpha", Mode::RedirectionAlpha),
        ("host", Mode::HostBackdrop),
        ("host_to_capture", Mode::Capture),
        ("host_to_alpha", Mode::RedirectionAlpha),
        ("host_again", Mode::HostBackdrop),
        ("back_to_capture", Mode::Capture),
    ] {
        frost::set_mode(mode);
        // Time the present itself: the hit mask is rebuilt inside it, so this
        // includes that cost rather than hiding it.
        let t = Instant::now();
        pres.present(probe, X, Y)?;
        let cost = t.elapsed();
        settle();
        let shot = grab_rect(X, Y, W, H).expect("shot");
        let (mean, min, max) = luma_stats(&shot);
        println!(
            "{label:16} diff={:6.2} edge={:5.2} luma mean={mean:6.1} min={min:5.1} max={max:5.1} spread={:5.1} present={:.3}ms hits={}",
            mean_diff(&base, &shot),
            edge(&shot),
            max - min,
            cost.as_secs_f64() * 1000.0,
            hits(probe, paper),
        );
        let _ = std::fs::write(format!("{out}/{label}.raw"), &shot);
    }

    // Resize while non-layered: the surface, the DIB and the mask all have to
    // follow, and the content must lay out again rather than stretch.
    let (nw, nh) = (720, 460);
    unsafe {
        let _ = SetWindowPos(probe, None, X, Y, nw, nh, SWP_NOACTIVATE);
    }
    let big = panel_rgba(nw, nh);
    pres = LayeredPresenter::new(nw, nh)?;
    pres.upload_rgba_strided(&big, (nw * 4) as usize);
    pres.present(probe, X, Y)?;
    settle();
    let shot = grab_rect(X, Y, nw, nh).expect("resized");
    println!(
        "alpha_resized    diff={:6.2} edge={:5.2} hits={}",
        mean_diff(&grab_rect(X, Y, nw, nh).expect("base2"), &shot),
        edge(&shot),
        hits_at(probe, paper, nw, nh),
    );
    let _ = std::fs::write(format!("{out}/alpha_resized.raw"), &shot);

    // The hit mask is the only new per-frame cost, so time it on its own at the
    // probe size and at the settings window's real size (893x720 at 175%).
    // Packing is branchless, so an all-opaque frame costs the same as a mixed
    // one; this is not a best case.
    for (w, h) in [(W, H), (1562, 1260)] {
        let frame = vec![0xFFu8; (w * h * 4) as usize];
        let t = Instant::now();
        for _ in 0..20 {
            hit::update(probe, w, h, &frame);
        }
        println!(
            "mask {:5}x{:<5} {:.3}ms/frame",
            w,
            h,
            t.elapsed().as_secs_f64() * 1000.0 / 20.0
        );
    }
    hit::clear(probe);

    // Steady state, not a single present: the one-shot numbers above include
    // the style switch and the first blit into a freshly changed surface.
    // Settings size is the worst case in the app, so measure it too.
    for (w, h) in [(W, H), (1562, 1260)] {
        unsafe {
            let _ = SetWindowPos(probe, None, X, Y, w, h, SWP_NOACTIVATE);
        }
        let frame = panel_rgba(w, h);
        let mut p = LayeredPresenter::new(w, h)?;
        for (label, mode) in [
            ("capture", Mode::Capture),
            ("alpha", Mode::RedirectionAlpha),
            ("host", Mode::HostBackdrop),
        ] {
            frost::set_mode(mode);
            // First present on its own: the host backdrop pays here for the
            // dispatcher queue, the compositor and a D3D11 device.
            let cold = Instant::now();
            p.upload_rgba_strided(&frame, (w * 4) as usize);
            p.present(probe, X, Y)?;
            let cold_ms = cold.elapsed().as_secs_f64() * 1000.0;
            let mut samples = Vec::new();
            for i in 0..40 {
                // Upload every iteration, as production does: the hit coverage
                // is packed inside it, so timing present alone would hide it.
                let t = Instant::now();
                p.upload_rgba_strided(&frame, (w * 4) as usize);
                p.present(probe, X, Y)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                // Skip the first few: they carry the mode transition.
                if i >= 8 {
                    samples.push(ms);
                }
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "steady {label:8} {w:5}x{h:<5} p50={:.3}ms p95={:.3}ms max={:.3}ms first={cold_ms:.3}ms (upload+present)",
                samples[samples.len() / 2],
                samples[samples.len() * 95 / 100],
                samples[samples.len() - 1],
            );
        }
    }
    Ok(())
}

/// Premultiplied RGBA from the shared panel geometry, which writes BGRA.
fn panel_rgba(w: i32, h: i32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    panel::fill_panel(&mut buf, w, h);
    for px in buf.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    buf
}

/// Centre, clear corner and clear margin, named by what they should hit.
fn hits(probe: HWND, paper: HWND) -> String {
    hits_at(probe, paper, W, H)
}

fn hits_at(probe: HWND, paper: HWND, w: i32, h: i32) -> String {
    let name = |pt: POINT| unsafe {
        let found = WindowFromPoint(pt);
        if found == probe {
            "probe"
        } else if found == paper {
            "paper"
        } else {
            "other"
        }
    };
    format!(
        "centre={} corner={} margin={}",
        name(POINT {
            x: X + w / 2,
            y: Y + h / 2
        }),
        name(POINT { x: X + 2, y: Y + 2 }),
        name(POINT {
            x: X + w / 2,
            y: Y + 2
        }),
    )
}

fn settle() {
    pump(Duration::from_millis(90));
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
    pump(Duration::from_millis(60));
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

/// Mean horizontal luma step: blur collapses it, so does a flat fill.
fn edge(rgba: &[u8]) -> f64 {
    let (mut sum, mut n) = (0u64, 0u64);
    for row in rgba.chunks((W * 4) as usize) {
        let px = row.as_chunks::<4>().0;
        for pair in px.windows(2) {
            let l = |p: [u8; 4]| p[0] as u64 + p[1] as u64 + p[2] as u64;
            sum += l(pair[0]).abs_diff(l(pair[1]));
            n += 1;
        }
    }
    if n == 0 {
        return f64::NAN;
    }
    sum as f64 / n as f64
}

fn luma_stats(rgba: &[u8]) -> (f64, f64, f64) {
    let (mut sum, mut n) = (0u64, 0u64);
    let (mut min, mut max) = (f64::MAX, f64::MIN);
    for p in rgba.as_chunks::<4>().0 {
        let v = (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0;
        min = min.min(v);
        max = max.max(v);
        sum += v as u64;
        n += 1;
    }
    (sum as f64 / n as f64, min, max)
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
            w!("alpha-present"),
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

/// The opaque pattern behind the probe.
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

/// The probe paints nothing itself: the presenter owns every pixel. It only
/// answers hit-tests, through the same helper production uses.
unsafe extern "system" fn probe_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(answer) = hit::nchittest(hwnd, msg, lp) {
        return answer;
    }
    match msg {
        // An opaque erase would overwrite the alpha the presenter laid down.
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
