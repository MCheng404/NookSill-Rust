//! DWM attribute switches and screen readback for the backdrop spike.
//!
//! Pulled in with `#[path = "common/dwm_probe.rs"] mod dwm_probe;`.
//!
//! `DWMWA_REDIRECTIONBITMAP_ALPHA` is missing from windows 0.62, whose
//! `DWMWA_LAST` is still 39. The value below comes from the 10.0.28000.0 SDK
//! header, where the attribute directly follows `DWMWA_SYSTEMBACKDROP_TYPE`.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

/// GDI redirection bitmap carries premultiplied alpha (Win11 build 26100+).
pub const REDIRECTIONBITMAP_ALPHA: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(39);

/// Every switch reports its HRESULT: a silently ignored attribute is the
/// failure mode this spike is looking for.
fn hr(result: windows::core::Result<()>) -> i32 {
    result.map_or_else(|e| e.code().0, |()| 0)
}

fn set_bool(hwnd: HWND, attr: DWMWINDOWATTRIBUTE, on: bool) -> i32 {
    let value: i32 = i32::from(on);
    hr(unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attr,
            (&value as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    })
}

fn set_backdrop(hwnd: HWND, kind: i32) -> i32 {
    hr(unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&kind as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    })
}

/// `-1` on every side makes the whole client area part of the frame, which is
/// what lets DWM draw its backdrop material behind client pixels.
fn extend(hwnd: HWND, whole: bool) -> i32 {
    let edge = if whole { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: edge,
        cxRightWidth: edge,
        cyTopHeight: edge,
        cyBottomHeight: edge,
    };
    hr(unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) })
}

pub fn acrylic(hwnd: HWND, on: bool) -> (i32, i32) {
    let kind = if on {
        DWMSBT_TRANSIENTWINDOW.0
    } else {
        DWMSBT_NONE.0
    };
    (extend(hwnd, on), set_backdrop(hwnd, kind))
}

pub fn redirection_alpha(hwnd: HWND, on: bool) -> i32 {
    set_bool(hwnd, REDIRECTIONBITMAP_ALPHA, on)
}

pub fn host_backdrop(hwnd: HWND, on: bool) -> i32 {
    set_bool(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, on)
}

/// Returns every attribute to its default so variants cannot inherit state.
pub fn reset(hwnd: HWND) {
    let _ = acrylic(hwnd, false);
    let _ = redirection_alpha(hwnd, false);
    let _ = host_backdrop(hwnd, false);
}

/// Blocks until DWM has composed one frame. Without it a "window hidden"
/// baseline can still read the previous variant off the screen.
pub fn settle() {
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
    }
}

/// Reads the window's rectangle straight off the composited desktop, so DWM
/// effects are included. The spike window is never excluded from capture.
///
/// Returns RGBA with alpha forced opaque: the caller writes a plain picture.
pub fn grab(hwnd: HWND) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut rc = RECT::default();
        GetWindowRect(hwnd, &mut rc).ok()?;
        grab_rect(rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
    }
}

/// Same readback for an explicit screen rectangle, so a baseline can be taken
/// before the probe window exists at all.
pub fn grab_rect(x: i32, y: i32, w: i32, h: i32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(None);
        if screen.0.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok();
        let mut rgba = Vec::new();
        if ok {
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // Negative height asks for top-down rows.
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
                rgba = Vec::with_capacity(bgra.len());
                for px in bgra.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if rgba.is_empty() {
            None
        } else {
            Some((w as u32, h as u32, rgba))
        }
    }
}
