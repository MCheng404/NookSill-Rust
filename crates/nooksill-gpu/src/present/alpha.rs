//! Presenting into a non-layered window's redirection bitmap.
//!
//! With `DWMWA_REDIRECTIONBITMAP_ALPHA` set, DWM reads the window surface as
//! premultiplied BGRA, so a plain `SRCCOPY` from the DIB carries alpha through.
//! No brush may touch the surface: GDI fills lay down alpha 0 or 255, never the
//! coverage the frame needs, which is why the whole rect is blitted at once.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, ValidateRect, HDC, SRCCOPY};

use crate::gpu::GpuError;

/// Copy the DIB over the whole client area, then validate it.
///
/// The windows here are borderless popups, so the client origin is the window
/// origin and no offset is needed. Validation matters because this paints
/// outside `WM_PAINT`: leaving the region dirty would let the next `WM_PAINT`
/// clear a frame that is already on screen.
pub fn blit(hwnd: HWND, src: HDC, width: i32, height: i32) -> Result<(), GpuError> {
    // SAFETY: `hwnd` and `src` are live for the call; the DC is released on
    // every path, including the failure one.
    unsafe {
        let dc = GetDC(Some(hwnd));
        if dc.0.is_null() {
            return Err(GpuError::Win32("GetDC(hwnd)"));
        }
        let copied = BitBlt(dc, 0, 0, width, height, Some(src), 0, 0, SRCCOPY);
        ReleaseDC(Some(hwnd), dc);
        copied.map_err(|_| GpuError::Win32("BitBlt (redirection bitmap)"))?;
        let _ = ValidateRect(Some(hwnd), None);
    }
    Ok(())
}
