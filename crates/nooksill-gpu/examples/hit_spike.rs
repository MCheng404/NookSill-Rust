//! Does a non-layered window still let the mouse fall through clear pixels?
//!
//! Run: cargo run -p nooksill-gpu --example hit_spike
//!
//! A layered window gets click-through for free: DWM hit-tests the per-pixel
//! alpha, so the rounded corners and the gaps between dock icons pass the mouse
//! to whatever is behind. Both proposed backdrop modes drop WS_EX_LAYERED, and
//! a plain window hit-tests its whole rectangle instead. This measures whether
//! answering WM_NCHITTEST with HTTRANSPARENT puts that behaviour back.
//!
//! `WindowFromPoint` is the probe: it skips windows that report HTTRANSPARENT,
//! so "paper" means the click fell through and "probe" means it was swallowed.

#[path = "common/panel.rs"]
mod panel;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, InvalidateRect, ReleaseDC, AC_SRC_ALPHA, AC_SRC_OVER,
    BLENDFUNCTION, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW,
    SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow, WindowFromPoint, MSG,
    PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const W: i32 = 560;
const H: i32 = 380;
const X: i32 = 240;
const Y: i32 = 220;

/// Whether wndproc answers HTTRANSPARENT on clear pixels.
static HIT: AtomicBool = AtomicBool::new(false);
/// The panel bytes, kept so hit-testing reads the same alpha that was painted.
static ALPHA: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Missing from windows 0.62; value taken from the 10.0.28000.0 SDK header.
const REDIRECTIONBITMAP_ALPHA: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(39);

fn redirection_alpha(hwnd: HWND) {
    let value: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            REDIRECTIONBITMAP_ALPHA,
            (&value as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Blocks until DWM has composed a frame, so the hit-test reads settled state.
fn settle() {
    unsafe {
        let _ = DwmFlush();
    }
}

fn alpha_at(x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x >= W || y >= H {
        return 0;
    }
    ALPHA
        .lock()
        .map(|b| b[((y * W + x) * 4 + 3) as usize])
        .unwrap_or(255)
}

/// Paints from the cached bytes so the hit-test and the pixels cannot diverge.
fn paint_cached(buf: &mut [u8], _w: i32, _h: i32) {
    if let Ok(src) = ALPHA.lock() {
        if src.len() == buf.len() {
            buf.copy_from_slice(&src);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut buf = vec![0u8; (W * H * 4) as usize];
    panel::fill_panel(&mut buf, W, H);
    *ALPHA.lock().expect("alpha cache") = buf;

    let paper = make_window(w!("NookSillHitPaper"), paper_proc, false)?;
    pump(Duration::from_millis(400));
    settle();

    // centre is inside the panel; outside is past the 24 px inset; corner is
    // inside the inset but clipped away by the 18 px radius.
    let points = [
        ("centre", W / 2, H / 2),
        ("outside", 6, 6),
        ("corner", 26, 26),
    ];
    println!("probe {W}x{H} at ({X},{Y}); alpha at the sample points:");
    for (label, px, py) in points {
        println!("  {label:<8} ({px:>3},{py:>3}) alpha={}", alpha_at(px, py));
    }
    println!(
        "\n{:<14} {:>9} {:>9} {:>9}",
        "variant", "centre", "outside", "corner"
    );

    for name in ["layered", "alpha_plain", "alpha_hit"] {
        let layered = name == "layered";
        HIT.store(name == "alpha_hit", Ordering::Relaxed);
        let hwnd = make_window(w!("NookSillHitProbe"), probe_proc, layered)?;
        if !layered {
            redirection_alpha(hwnd);
        }
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND::default()),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if layered {
            present_layered(hwnd);
        } else {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        pump(Duration::from_millis(700));
        settle();

        let mut cells = Vec::new();
        for (_label, px, py) in points {
            let hit = unsafe {
                WindowFromPoint(POINT {
                    x: X + px,
                    y: Y + py,
                })
            };
            cells.push(if hit == hwnd {
                "probe"
            } else if hit == paper {
                "paper"
            } else {
                "other"
            });
        }
        println!("{name:<14} {:>9} {:>9} {:>9}", cells[0], cells[1], cells[2]);
        let _ = unsafe { DestroyWindow(hwnd) };
        pump(Duration::from_millis(120));
    }

    let _ = unsafe { DestroyWindow(paper) };
    println!("\nprobe = click swallowed, paper = click fell through");
    Ok(())
}

/// The path the dock uses today, as the control group.
fn present_layered(hwnd: HWND) {
    unsafe {
        let hdc = GetDC(Some(hwnd));
        if hdc.0.is_null() {
            return;
        }
        if let Some(dib) = panel::make_dib(hdc, W, H, paint_cached) {
            let dst = POINT { x: X, y: Y };
            let size = SIZE { cx: W, cy: H };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(dib.mem),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            dib.dispose();
        }
        ReleaseDC(Some(hwnd), hdc);
    }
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
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn make_window(
    class: windows::core::PCWSTR,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    layered: bool,
) -> Result<HWND, Box<dyn std::error::Error>> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }
    let paper = class == w!("NookSillHitPaper");
    let ex = if layered {
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST
    } else {
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST
    };
    let (x, y, w, h) = if paper {
        (X - 40, Y - 40, W + 80, H + 80)
    } else {
        (X, Y, W, H)
    };
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            class,
            class,
            WS_POPUP,
            x,
            y,
            w,
            h,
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
    match msg {
        0x0014 => LRESULT(1),
        0x000F => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            panel::blit_dib(hdc, rc.right, rc.bottom, panel::fill_checker);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn probe_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        0x0014 => LRESULT(1),
        // WM_NCHITTEST: lParam packs signed screen coordinates.
        0x0084 => {
            if HIT.load(Ordering::Relaxed) {
                let sx = (lp.0 & 0xFFFF) as i16 as i32;
                let sy = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut pt = POINT { x: sx, y: sy };
                if windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt).as_bool()
                    && alpha_at(pt.x, pt.y) == 0
                {
                    // HTTRANSPARENT
                    return LRESULT(-1);
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        0x000F => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            panel::blit_dib(hdc, rc.right, rc.bottom, paint_cached);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
