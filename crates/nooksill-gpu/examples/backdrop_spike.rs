//! Feasibility spike: can DWM supply the blur behind a NON-layered window?
//!
//! ```text
//! cargo run -q -p nooksill-gpu --example backdrop_spike -- <out_dir> [variant]
//! ```
//!
//! The production path is `WS_EX_LAYERED` + `UpdateLayeredWindow`: the app
//! hands DWM a finished bitmap, so there is no surface for a backdrop brush to
//! attach to and the background must be captured by hand. This spike builds a
//! plain popup instead and asks DWM for the material directly.
//!
//! Variants, each screenshotted off the composited desktop:
//! - `plain`         opaque GDI fill, the control case
//! - `acrylic`       frame extended over the client + transient-window material
//! - `alpha`         redirection bitmap honoured as premultiplied alpha
//! - `acrylic_alpha` both at once: material behind, per-pixel alpha on top
//! - `host`          raw HostBackdropBrush through Windows.UI.Composition
//! - `acrylic_focus` acrylic again, this time with the window activated
//!
//! Two numbers per variant, both against the same desktop rect grabbed with
//! the window hidden: `diff` is the mean absolute channel change (0 means the
//! window contributed nothing) and `edge` is the mean horizontal luma step
//! (a blur collapses it, an opaque fill collapses it too, so read the pair).

#[path = "common/bmp.rs"]
mod bmp;
#[path = "common/dwm_probe.rs"]
mod dwm_probe;
#[path = "common/host_brush.rs"]
mod host_brush;
#[path = "common/host_surface.rs"]
mod host_surface;
#[path = "common/panel.rs"]
mod panel;

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetWindowLongPtrW, PeekMessageW, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, GWL_STYLE, HWND_TOP, MSG, PM_REMOVE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
    SW_SHOWNOACTIVATE, WNDCLASSW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_THICKFRAME,
};

const W: i32 = 560;
const H: i32 = 380;
const X: i32 = 240;
const Y: i32 = 220;
/// What `wndproc` paints: 0 opaque, 1 alpha-zero clear, 2 premultiplied panel.
static PAINT: AtomicU8 = AtomicU8::new(0);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "scratch/spike".to_owned());
    let only = args.next();
    std::fs::create_dir_all(&out)?;

    // Without this the window rect is DPI-virtualised while the screen DC is
    // in physical pixels, so every grab lands on the wrong region.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let paper = make_paper()?;
    pump(Duration::from_millis(400));
    dwm_probe::settle();
    // One static baseline, taken before the probe window exists: hiding and
    // re-grabbing per variant raced DWM and produced shifted numbers.
    let base = dwm_probe::grab_rect(X, Y, W, H);
    if let Some((w, h, rgba)) = &base {
        bmp::write_bmp(&format!("{out}/base.bmp"), *w, *h, rgba, |_, _| [0, 0, 0])?;
    }
    let base_edge = base.as_ref().map_or(f64::NAN, |b| edge_energy(&b.2, b.0));
    let hwnd = make_window()?;
    println!(
        "window {W}x{H} at ({X},{Y}), non-layered, WS_POPUP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST"
    );
    println!("backing: opaque checkerboard window; baseline edge {base_edge:.2}\n");
    println!(
        "{:<15} {:>10} {:>10} {:>8}  attributes",
        "variant", "diff", "edge", "shot"
    );

    let variants = [
        "plain",
        "acrylic",
        "alpha",
        "acrylic_alpha",
        "host",
        "host_behind",
        "host_dib",
        "host_resize",
        "acrylic_frame",
        "acrylic_focus",
    ];
    for name in variants {
        if only.as_deref().is_some_and(|want| want != name) {
            continue;
        }
        // Scoped to the iteration: the brush must outlive the screenshot but
        // must not leak into the next variant.
        let mut held = None;
        let mut held_surface = None;
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        dwm_probe::reset(hwnd);
        framed(hwnd, name == "acrylic_frame");
        pump(Duration::from_millis(160));

        let notes = apply(hwnd, name, &out, &mut held, &mut held_surface);
        let mode = match name {
            "plain" => 0,
            "acrylic" | "acrylic_focus" | "acrylic_frame" => 1,
            "host_dib" | "host_resize" => 1,
            _ => 2,
        };
        PAINT.store(mode, Ordering::Relaxed);
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        // Both windows are topmost; force the probe above the backing so the
        // material samples the checkerboard and not whatever else is on screen.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if name == "acrylic_focus" {
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
        repaint(hwnd);
        // The system material needs several composed frames before it starts
        // sampling; at 900 ms acrylic still read as a flat sheet.
        pump(Duration::from_millis(1600));
        dwm_probe::settle();
        pump(Duration::from_millis(200));
        dwm_probe::settle();

        let shot = dwm_probe::grab(hwnd);
        let (diff, edge) = match (&base, &shot) {
            (Some(b), Some(s)) => (mean_diff(&b.2, &s.2), edge_energy(&s.2, s.0)),
            _ => (f64::NAN, f64::NAN),
        };
        if let Some((w, h, rgba)) = &shot {
            let path = format!("{out}/{name}.bmp");
            bmp::write_bmp(&path, *w, *h, rgba, |_, _| [0, 0, 0])?;
        }
        println!(
            "{name:<15} {diff:>10.2} {edge:>10.2} {:>8}  {notes}",
            shot.as_ref().map_or("fail", |_| "ok")
        );
        drop(held_surface);
        drop(held);
    }

    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    pump(Duration::from_millis(120));
    let _ = unsafe { DestroyWindow(hwnd) };
    let _ = unsafe { DestroyWindow(paper) };
    println!("\nshots in {out}");
    Ok(())
}

/// Applies one variant and returns the HRESULTs worth reading.
fn apply(
    hwnd: HWND,
    name: &str,
    out: &str,
    held: &mut Option<host_brush::HostBrush>,
    surface: &mut Option<host_surface::HostSurface>,
) -> String {
    match name {
        "plain" => "none".to_owned(),
        "acrylic" | "acrylic_focus" | "acrylic_frame" => {
            let (frame, kind) = dwm_probe::acrylic(hwnd, true);
            format!("extend={frame:#x} backdrop={kind:#x}")
        }
        "alpha" => format!(
            "redir_alpha={:#x}",
            dwm_probe::redirection_alpha(hwnd, true)
        ),
        "acrylic_alpha" => {
            let (frame, kind) = dwm_probe::acrylic(hwnd, true);
            let alpha = dwm_probe::redirection_alpha(hwnd, true);
            format!("extend={frame:#x} backdrop={kind:#x} redir_alpha={alpha:#x}")
        }
        "host" | "host_behind" => {
            let flag = dwm_probe::host_backdrop(hwnd, true);
            let behind = name == "host_behind";
            let alpha = if behind {
                dwm_probe::redirection_alpha(hwnd, true)
            } else {
                0
            };
            match host_brush::attach(hwnd, W as f32, H as f32, !behind) {
                Ok(brush) => {
                    *held = Some(brush);
                    format!("use_host={flag:#x} redir_alpha={alpha:#x} brush=ok")
                }
                Err(e) => format!("use_host={flag:#x} brush=ERR {e}"),
            }
        }
        "host_dib" => {
            let flag = dwm_probe::host_backdrop(hwnd, true);
            match host_brush::attach(hwnd, W as f32, H as f32, true) {
                Ok(brush) => {
                    let mut buf = vec![0u8; (W * H * 4) as usize];
                    panel::fill_panel(&mut buf, W, H);
                    let note = match host_surface::attach(&brush, W as u32, H as u32) {
                        Ok(s) => match s.upload(&buf) {
                            Ok(()) => {
                                *surface = Some(s);
                                "content=ok".to_owned()
                            }
                            Err(e) => format!("content=UPLOAD_ERR {e}"),
                        },
                        Err(e) => format!("content=ERR {e}"),
                    };
                    *held = Some(brush);
                    format!("use_host={flag:#x} {note}")
                }
                Err(e) => format!("use_host={flag:#x} brush=ERR {e}"),
            }
        }
        "host_resize" => resize_case(hwnd, name, out, held, surface),
        _ => "unknown".to_owned(),
    }
}

/// Grows the window after the surface is already live. ADR-119's CPU path broke
/// exactly here once before, so the material and the content are checked at the
/// new size rather than assumed to follow.
fn resize_case(
    hwnd: HWND,
    name: &str,
    out: &str,
    held: &mut Option<host_brush::HostBrush>,
    surface: &mut Option<host_surface::HostSurface>,
) -> String {
    let flag = dwm_probe::host_backdrop(hwnd, true);
    let brush = match host_brush::attach(hwnd, W as f32, H as f32, true) {
        Ok(b) => b,
        Err(e) => return format!("brush=ERR {e}"),
    };
    let mut s = match host_surface::attach(&brush, W as u32, H as u32) {
        Ok(s) => s,
        Err(e) => return format!("surface=ERR {e}"),
    };
    let mut buf = vec![0u8; (W * H * 4) as usize];
    panel::fill_panel(&mut buf, W, H);
    if let Err(e) = s.upload(&buf) {
        return format!("upload1=ERR {e}");
    }
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    pump(Duration::from_millis(1200));
    dwm_probe::settle();
    shot(hwnd, &format!("{out}/{name}_a.bmp"));

    let (w2, h2) = (W + 160, H + 80);
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            w2,
            h2,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    if let Err(e) = brush.resize(w2 as f32, h2 as f32) {
        return format!("brush_resize=ERR {e}");
    }
    if let Err(e) = s.resize(w2 as u32, h2 as u32) {
        return format!("surface_resize=ERR {e}");
    }
    let mut buf2 = vec![0u8; (w2 * h2 * 4) as usize];
    panel::fill_panel(&mut buf2, w2, h2);
    if let Err(e) = s.upload(&buf2) {
        return format!("upload2=ERR {e}");
    }
    pump(Duration::from_millis(1200));
    dwm_probe::settle();
    shot(hwnd, &format!("{out}/{name}_b.bmp"));

    *held = Some(brush);
    *surface = Some(s);
    format!("use_host={flag:#x} {W}x{H} -> {w2}x{h2} ok")
}

fn shot(hwnd: HWND, path: &str) {
    if let Some((w, h, rgba)) = dwm_probe::grab(hwnd) {
        let _ = bmp::write_bmp(path, w, h, &rgba, |_, _| [0, 0, 0]);
    }
}

/// DWM's backdrop material is documented for framed windows; a borderless
/// popup may accept the attribute and still draw plain frame glass. This
/// toggles a real caption and sizing border to separate these two cases.
fn framed(hwnd: HWND, on: bool) {
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let bits = WS_CAPTION.0 | WS_THICKFRAME.0;
        let next = if on { cur | bits } else { cur & !bits };
        SetWindowLongPtrW(hwnd, GWL_STYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn repaint(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
    pump(Duration::from_millis(60));
}

/// Mean absolute channel difference; alpha is ignored, it is forced opaque.
fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return f64::NAN;
    }
    let mut sum = 0u64;
    let mut n = 0u64;
    for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for c in 0..3 {
            sum += x[c].abs_diff(y[c]) as u64;
            n += 1;
        }
    }
    sum as f64 / n as f64
}

/// Mean horizontal luma step over the middle band: high-frequency content.
fn edge_energy(rgba: &[u8], w: u32) -> f64 {
    let px = rgba.as_chunks::<4>().0;
    let luma = |p: &[u8; 4]| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let (mut sum, mut n) = (0.0f64, 0u64);
    for y in (H as u32 / 4)..(H as u32 * 3 / 4) {
        for x in 1..w {
            let i = (y * w + x) as usize;
            sum += (luma(&px[i]) - luma(&px[i - 1])).abs();
            n += 1;
        }
    }
    sum / n as f64
}

fn pump(for_: Duration) {
    let end = Instant::now() + for_;
    let mut msg = MSG::default();
    while Instant::now() < end {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Opaque high-frequency backing, so "did DWM blur it" is a measurable
/// question instead of a guess over a flat patch of wallpaper.
fn make_paper() -> Result<HWND, Box<dyn std::error::Error>> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        hInstance: instance.into(),
        lpfnWndProc: Some(paper_proc),
        lpszClassName: w!("NookSillBackdropPaper"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("NookSillBackdropPaper"),
            w!("backdrop_paper"),
            WS_POPUP,
            X - 40,
            Y - 40,
            W + 80,
            H + 80,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    Ok(hwnd)
}

unsafe extern "system" fn paper_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == 0x000F {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            panel::blit_dib(hdc, rc.right, rc.bottom, panel::fill_checker);
            let _ = EndPaint(hwnd, &ps);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn make_window() -> Result<HWND, Box<dyn std::error::Error>> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        hInstance: instance.into(),
        lpfnWndProc: Some(wndproc),
        lpszClassName: w!("NookSillBackdropSpike"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("NookSillBackdropSpike"),
            w!("backdrop_spike"),
            WS_POPUP,
            X,
            Y,
            W,
            H,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    Ok(hwnd)
}

/// GDI solid fill. On a 32-bit window surface the alpha byte lands at 0, which
/// is exactly what the backdrop material needs to show through.
fn solid_fill(hdc: windows::Win32::Graphics::Gdi::HDC, rc: &RECT, bgr: u32) {
    unsafe {
        let brush = CreateSolidBrush(COLORREF(bgr));
        if !brush.0.is_null() {
            let _ = FillRect(hdc, rc, brush);
            let _ = DeleteObject(brush.into());
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // GDI must not lay down an opaque background: its alpha would fight
        // both the backdrop material and the redirection-bitmap alpha.
        0x0014 => LRESULT(1),
        0x000F => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                match PAINT.load(Ordering::Relaxed) {
                    0 => solid_fill(hdc, &rc, 0x0034_2c28),
                    // Black with alpha 0 is what DWM reads as "show the
                    // material here"; TuckPane clears the same way.
                    1 => solid_fill(hdc, &rc, 0),
                    _ => panel::blit_dib(hdc, rc.right, rc.bottom, panel::fill_panel),
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
