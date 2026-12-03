//! Does the first capture after `WDA_EXCLUDEFROMCAPTURE` still see the window?
//!
//! The dock sets the display affinity and, on the CPU path, captures in the same
//! tick (`step_frost` -> `start_live_frost` -> `Spec::apply_soft`). Affinity is a
//! DWM-side change, so if it has not landed yet the capture contains the bar's
//! own pixels, which then get blurred into the bar's background and read as a
//! one-frame brightening.
//!
//! The probe puts a window filled with a colour the backdrop cannot produce over
//! a known pattern, then captures at increasing delays and counts how many
//! pixels of the capture are that colour. Zero means the exclusion has landed;
//! non-zero means that frame fed on itself.
//!
//! ```text
//! cargo run --release -p nooksill-gpu --example affinity_race -- [out_dir]
//! ```

use std::time::{Duration, Instant};

use glass_backdrop::capture::DesktopCapture;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, ValidateRect, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW,
    SetWindowDisplayAffinity, ShowWindow, TranslateMessage, MSG, PM_REMOVE, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// The probe window's fill: magenta, which the blue/amber/white pattern behind
/// it never produces.
const MARK: [u8; 3] = [255, 0, 255];
const W: i32 = 640;
const H: i32 = 200;
const X: i32 = 300;
const Y: i32 = 300;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/affinity".to_string());
    std::fs::create_dir_all(&out)?;

    let paper = make_window(X - 40, Y - 40, W + 80, H + 80, w!("AffinityPaper"))?;
    let probe = make_window(X, Y, W, H, w!("AffinityProbe"))?;
    unsafe {
        let _ = ShowWindow(paper, SW_SHOWNOACTIVATE);
    }
    paint(paper, W + 80, H + 80, fill_checker);
    unsafe {
        let _ = ShowWindow(probe, SW_SHOWNOACTIVATE);
    }
    paint(probe, W, H, fill_mark);
    pump(150);

    println!("probe {W}x{H} at ({X},{Y}), magenta fill, pattern behind\n");

    // Control: visible and not excluded, so the capture must see the window.
    let mut cap = DesktopCapture::new(true)?;
    let seen = grab(&mut cap, probe);
    println!(
        "not excluded     mark_px={:7} of {} px",
        count_mark(&seen),
        seen.1 * seen.2
    );
    let _ = std::fs::write(format!("{out}/not_excluded.raw"), &seen.0);

    // The real ordering: exclude, then capture with no delay at all. Each round
    // re-arms the race by handing the window back and letting DWM settle.
    for (label, flushes) in [
        ("same tick", 0u32),
        ("1 flush", 1),
        ("2 flush", 2),
        ("4 flush", 4),
    ] {
        rearm(probe);
        let t0 = Instant::now();
        unsafe {
            let _ = SetWindowDisplayAffinity(probe, WDA_EXCLUDEFROMCAPTURE);
        }
        for _ in 0..flushes {
            unsafe {
                let _ = DwmFlush();
            }
        }
        let mut c = DesktopCapture::new(true)?;
        let shot = grab(&mut c, probe);
        println!(
            "{label:<16} mark_px={:7}  elapsed={:6.2} ms",
            count_mark(&shot),
            t0.elapsed().as_secs_f64() * 1e3
        );
        let _ = std::fs::write(format!("{out}/{}.raw", label.replace(' ', "_")), &shot.0);
    }

    // A message pump instead of a flush, which is what the dock loop does
    // between ticks.
    for ms in [1u64, 4, 8, 16, 32] {
        rearm(probe);
        unsafe {
            let _ = SetWindowDisplayAffinity(probe, WDA_EXCLUDEFROMCAPTURE);
        }
        pump(ms);
        let mut c = DesktopCapture::new(true)?;
        let shot = grab(&mut c, probe);
        println!("pump {ms:>2} ms       mark_px={:7}", count_mark(&shot));
    }

    unsafe {
        let _ = SetWindowDisplayAffinity(probe, WDA_NONE);
    }
    Ok(())
}

/// Hand the window back to capture and let the change land before re-arming.
fn rearm(hwnd: HWND) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
    }
    pump(80);
}

fn grab(cap: &mut DesktopCapture, hwnd: HWND) -> (Vec<u8>, u32, u32) {
    match cap.capture_behind_pct(hwnd.0 as isize, 100) {
        Ok(Some((bits, w, h))) => (bits.to_vec(), w, h),
        _ => (Vec::new(), 0, 0),
    }
}

/// Pixels close enough to the probe's fill to have come from the probe itself.
fn count_mark(shot: &(Vec<u8>, u32, u32)) -> usize {
    shot.0
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| {
            // Captures come back BGRA.
            p[0].abs_diff(MARK[2]) <= 12
                && p[1].abs_diff(MARK[1]) <= 12
                && p[2].abs_diff(MARK[0]) <= 12
        })
        .count()
}

fn fill_mark(buf: &mut [u8], w: i32, h: i32) {
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            buf[i] = MARK[2];
            buf[i + 1] = MARK[1];
            buf[i + 2] = MARK[0];
            buf[i + 3] = 255;
        }
    }
}

/// Multi-scale backdrop: coarse blocks plus fine stripes, so a blur is visible
/// as loss of the stripes rather than guessed from a colour shift.
fn fill_checker(buf: &mut [u8], w: i32, h: i32) {
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let block = ((x / 64) + (y / 64)) % 2 == 0;
            let stripe = x % 6 < 3;
            let (b, g, r) = if stripe {
                (250, 250, 250)
            } else if block {
                (200, 120, 40)
            } else {
                (40, 170, 220)
            };
            buf[i] = b;
            buf[i + 1] = g;
            buf[i + 2] = r;
            buf[i + 3] = 255;
        }
    }
}

/// Lay opaque pixels on a plain window and validate it, so no later `WM_PAINT`
/// clears what was just drawn. GDI cannot write the alpha byte, so the pixels go
/// through a DIB.
fn paint(hwnd: HWND, w: i32, h: i32, fill: fn(&mut [u8], i32, i32)) {
    unsafe {
        let dc = GetDC(Some(hwnd));
        if dc.0.is_null() {
            return;
        }
        let info = BITMAPINFO {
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
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .unwrap_or_default();
        if !bmp.0.is_null() && !bits.is_null() {
            let buf = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
            fill(buf, w, h);
            let mem = CreateCompatibleDC(Some(dc));
            let old = SelectObject(mem, bmp.into());
            let _ = BitBlt(dc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
            let _ = SelectObject(mem, old);
            let _ = DeleteDC(mem);
            let _ = DeleteObject(bmp.into());
        }
        let _ = ReleaseDC(Some(hwnd), dc);
        let _ = ValidateRect(Some(hwnd), None);
    }
}

fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    let mut msg = MSG::default();
    while Instant::now() < until {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn make_window(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    name: windows::core::PCWSTR,
) -> Result<HWND, Box<dyn std::error::Error>> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        hInstance: instance.into(),
        lpfnWndProc: Some(wndproc),
        lpszClassName: name,
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            name,
            name,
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
    Ok(hwnd)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
