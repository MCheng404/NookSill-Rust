//! Which surface owns a window's pixels, and the switch each mode needs.
//!
//! The three frost implementations disagree about the window itself, not just
//! about the pixels: capture needs `WS_EX_LAYERED`, the other two must not have
//! it. Reconciling here rather than at `CreateWindowExW` keeps all six window
//! constructors unchanged and lets the mode change while the window is alive.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWINDOWATTRIBUTE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED,
};

use crate::frost::Mode;
use crate::gpu::GpuError;

/// The redirection bitmap carries premultiplied alpha (Win11 build 26100+).
///
/// Absent from windows 0.62, whose `DWMWA_LAST` is still 39; the value comes
/// from the 10.0.28000.0 SDK header, where it follows `DWMWA_SYSTEMBACKDROP_TYPE`.
pub const REDIRECTIONBITMAP_ALPHA: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(39);

/// Set a DWM attribute from a BOOL-sized value.
fn set_flag(hwnd: HWND, attr: DWMWINDOWATTRIBUTE, on: bool) -> Result<(), GpuError> {
    let value: i32 = i32::from(on);
    // SAFETY: the pointer refers to a live i32 of exactly the declared size.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attr,
            (&value as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    }
    .map_err(|_| GpuError::Win32("DwmSetWindowAttribute"))
}

/// The surface mode already applied to one window.
///
/// Keyed by handle as well as mode: a presenter outlives a window in the panel
/// slots, so a reused presenter must not trust the previous window's state.
#[derive(Debug, Default)]
pub struct Target {
    hwnd: isize,
    applied: Option<Mode>,
}

impl Target {
    /// The window this state belongs to, once a present has touched one.
    pub fn window(&self) -> Option<HWND> {
        (self.hwnd != 0).then_some(HWND(self.hwnd as *mut _))
    }

    /// Bring the window in line with `mode`, skipping the syscalls when it
    /// already is. Called on every present, so the fast path must stay cheap.
    pub fn sync(&mut self, hwnd: HWND, mode: Mode) -> Result<(), GpuError> {
        let handle = hwnd.0 as isize;
        if self.hwnd == handle && self.applied == Some(mode) {
            return Ok(());
        }
        // Only the layered path may keep the flag; DWM ignores per-pixel alpha
        // on a layered window and `UpdateLayeredWindow` owns it outright.
        let layered = mode == Mode::Capture;
        // SAFETY: the handle belongs to this process for the whole call.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let bit = WS_EX_LAYERED.0 as isize;
            let want = if layered { style | bit } else { style & !bit };
            if want != style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
                // An ex-style change only takes effect after a frame change.
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        // Both non-layered modes need it. The visual tree only covers the
        // material's silhouette, and whatever it leaves untouched shows the
        // window's own redirection bitmap: opaque black without this flag.
        // Measured on a dock-shaped frame, clipping the backdrop alone turned
        // the clear margin from a blurred slab into black (drift 74.9 -> 140.8).
        set_flag(hwnd, REDIRECTIONBITMAP_ALPHA, mode != Mode::Capture)?;
        // Non-UWP windows need this before `CreateHostBackdropBrush` shows
        // anything. Cleared again for the other modes so DWM does not keep
        // compositing a material behind pixels that already cover it.
        set_flag(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            mode == Mode::HostBackdrop,
        )?;
        self.hwnd = handle;
        self.applied = Some(mode);
        Ok(())
    }
}
