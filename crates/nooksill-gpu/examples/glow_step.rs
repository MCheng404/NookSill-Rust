//! Does the soft-light field jump on the real capture path?
//!
//! Glow is a W3C soft-light overlay whose source is a 4x4 luma field sampled
//! from the capture. On a dark backdrop a dark field darkens the surface, so a
//! field that momentarily goes neutral (0.5) or switches to the fixed
//! `ambient()` field reads as a sudden brightening. `Field::sample` returns a
//! flat 0.5 whenever the buffer is shorter than w*h*4, which would be exactly
//! that jump.
//!
//! This samples the real capturer many times over a real window and reports the
//! field mean per sample, how many samples came back neutral, and the largest
//! frame-to-frame step. It also renders the same dark backdrop under the three
//! fields so the size of the step is a number, not a guess.
//!
//! ```text
//! cargo run --release -p nooksill-gpu --example glow_step -- [samples] [out_dir]
//! ```

use std::time::{Duration, Instant};

use glass_backdrop::capture::DesktopCapture;
use nooksill_settings::glow::{soft_light, Field};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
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
    WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

const W: i32 = 700;
const H: i32 = 420;
const X: i32 = 320;
const Y: i32 = 260;

/// The user's setting, not the default: the step scales with this.
const STRENGTH: f32 = 0.80;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let samples: usize = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);
    let out = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/glow".to_string());
    std::fs::create_dir_all(&out)?;

    let paper = make_window(X - 60, Y - 60, W + 120, H + 120, w!("GlowPaper"))?;
    unsafe {
        let _ = ShowWindow(paper, SW_SHOWNOACTIVATE);
    }
    paint(paper, W + 120, H + 120, fill_dark);
    let probe = make_window(X, Y, W, H, w!("GlowProbe"))?;
    unsafe {
        let _ = ShowWindow(probe, SW_SHOWNOACTIVATE);
        let _ = SetWindowDisplayAffinity(probe, WDA_EXCLUDEFROMCAPTURE);
    }
    paint(probe, W, H, fill_dark);
    pump(150);

    let mut cap = DesktopCapture::new(true)?;
    let mut means: Vec<f32> = Vec::new();
    let mut neutral = 0usize;
    let mut short_buf = 0usize;
    let mut failed = 0usize;
    let mut biggest = (0.0f32, 0usize);
    let t0 = Instant::now();
    for i in 0..samples {
        match cap.capture_behind_pct(probe.0 as isize, 25) {
            Ok(Some((bits, w, h))) => {
                let (w, h) = (w as usize, h as usize);
                if bits.len() < w * h * 4 {
                    short_buf += 1;
                }
                let f = Field::sample(bits, w, h);
                let m = mean(f);
                if (m - 0.5).abs() < 1e-6 {
                    neutral += 1;
                }
                if let Some(prev) = means.last() {
                    let d = (m - prev).abs();
                    if d > biggest.0 {
                        biggest = (d, i);
                    }
                }
                means.push(m);
            }
            _ => failed += 1,
        }
        pump(12);
    }
    println!(
        "samples={samples}  elapsed={:.2}s",
        t0.elapsed().as_secs_f64()
    );
    println!("capture failed={failed}  short buffer={short_buf}  neutral(0.5) field={neutral}");
    if let (Some(lo), Some(hi)) = (
        means.iter().copied().reduce(f32::min),
        means.iter().copied().reduce(f32::max),
    ) {
        println!("field mean range {lo:.4} .. {hi:.4}");
    }
    println!(
        "largest frame-to-frame step {:.4} at sample {}",
        biggest.0, biggest.1
    );

    // How much does a field switch actually move a dark surface?
    println!("\nsoft-light on a dark backdrop, strength {STRENGTH:.2}");
    println!("backdrop   sampled(0.15)  neutral(0.50)  ambient(max 0.66)");
    for cb in [0.08f32, 0.12, 0.18, 0.25, 0.40] {
        let a = blend(cb, 0.15);
        let b = blend(cb, 0.50);
        let c = blend(cb, 0.66);
        println!(
            "{cb:.2}       {a:.4} ({:3})   {b:.4} ({:3})   {c:.4} ({:3})",
            srgb(a),
            srgb(b),
            srgb(c)
        );
    }
    let amb = Field::ambient();
    println!(
        "\nambient() mean={:.4}  min={:.4}  max={:.4}",
        mean(amb),
        amb.luma
            .iter()
            .flatten()
            .copied()
            .reduce(f32::min)
            .unwrap_or(0.0),
        amb.luma
            .iter()
            .flatten()
            .copied()
            .reduce(f32::max)
            .unwrap_or(0.0)
    );
    let _ = std::fs::write(
        format!("{out}/field_means.txt"),
        means
            .iter()
            .map(|m| format!("{m:.6}\n"))
            .collect::<String>(),
    );

    // Phase two: the field is a whole-image average, so a bright region behind
    // the window moves it even when the blurred texture barely changes. Measure
    // how far a partial bright block pushes the field, and what that does to a
    // dark surface at the user's strength.
    println!("\nbright block behind the window -> field -> dark surface (cb=0.12)");
    println!("cover%   field mean   byte   delta vs dark");
    let base = means.first().copied().unwrap_or(0.1158);
    let base_byte = srgb(blend(0.12, base));
    for pct in [0usize, 5, 15, 30, 60, 100] {
        BRIGHT_PCT.store(pct, std::sync::atomic::Ordering::Relaxed);
        paint(paper, W + 120, H + 120, fill_with_block);
        pump(60);
        match cap.capture_behind_pct(probe.0 as isize, 25) {
            Ok(Some((bits, w, h))) => {
                let f = Field::sample(bits, w as usize, h as usize);
                let m = mean(f);
                let b = srgb(blend(0.12, m));
                println!(
                    "{pct:>5}%   {m:.4}      {b:3}   {:+}",
                    b as i32 - base_byte as i32
                );
            }
            _ => println!("{pct:>5}%   capture failed"),
        }
    }
    BRIGHT_PCT.store(0, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Share of the backdrop covered by a white block, set by the second phase.
static BRIGHT_PCT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Dark backdrop plus a white block in the top-left covering the configured
/// share of the area, so the field moves without the whole desktop changing.
fn fill_with_block(buf: &mut [u8], w: i32, h: i32) {
    fill_dark(buf, w, h);
    let pct = BRIGHT_PCT.load(std::sync::atomic::Ordering::Relaxed);
    if pct == 0 {
        return;
    }
    let bw = ((w as f32) * (pct as f32 / 100.0).sqrt()).round() as i32;
    let bh = ((h as f32) * (pct as f32 / 100.0).sqrt()).round() as i32;
    for y in 0..bh.min(h) {
        for x in 0..bw.min(w) {
            let i = ((y * w + x) * 4) as usize;
            buf[i] = 250;
            buf[i + 1] = 250;
            buf[i + 2] = 250;
            buf[i + 3] = 255;
        }
    }
}

/// Soft-light then mix by strength, which is what the overlay mesh does.
fn blend(cb: f32, cs: f32) -> f32 {
    cb * (1.0 - STRENGTH) + soft_light(cb, cs) * STRENGTH
}

fn srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

fn mean(f: Field) -> f32 {
    f.luma.iter().flatten().sum::<f32>() / 16.0
}

/// A dark desktop, the case where losing the field brightens the surface.
fn fill_dark(buf: &mut [u8], w: i32, h: i32) {
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let v = (24 + ((x / 40 + y / 40) % 2) * 10) as u8;
            buf[i] = v + 6;
            buf[i + 1] = v;
            buf[i + 2] = v;
            buf[i + 3] = 255;
        }
    }
}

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
