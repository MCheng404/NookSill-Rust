//! Hover preview host: live DWM thumbnails or a plain window-title list.
//!
//! DWM thumbnail calls and all Win32 window work stay on the UI thread. The
//! popup is non-modal and owns no timer: the dock loop polls the cursor and
//! calls [`PreviewHost::close`] when the pointer leaves both surfaces.

use std::sync::mpsc::{self, Receiver, Sender};

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    LoadCursorW, RegisterClassW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA,
    IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNA, WM_ERASEBKGND, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::app_window::AppWindow;
use crate::preview_visual::{
    cell_rect, close_rect, fitted_grid, fitted_list, hit_cell, hit_close, paint_cells, thumb_rect,
    Cell,
};

pub use crate::preview_visual::{cell_size, grid};

/// State reached from the window procedure through `GWLP_USERDATA`.
struct HostState {
    cells: Vec<Cell>,
    list_mode: bool,
    dark: bool,
    hot: Option<usize>,
    close_hot: Option<usize>,
    ui: Sender<PreviewEvent>,
}

/// Event reported to the dock loop.
#[derive(Clone, Copy, Debug)]
pub enum PreviewEvent {
    /// Activate this window.
    Pick(isize),
    /// Close this window.
    Close(isize),
}

/// Non-modal preview window. Create on demand, destroy on every close.
pub struct PreviewHost {
    hwnd: Option<HWND>,
    state: Option<Box<HostState>>,
    rx: Receiver<PreviewEvent>,
    tx: Sender<PreviewEvent>,
}

impl Default for PreviewHost {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            hwnd: None,
            state: None,
            rx,
            tx,
        }
    }
}

impl std::fmt::Debug for PreviewHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewHost")
            .field("open", &self.state.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for PreviewHost {
    fn drop(&mut self) {
        self.close();
    }
}

/// Caller-supplied placement, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Grid and cell size fitted to the available work area.
#[must_use]
pub fn grid_fit(n: usize, max_w: i32, max_h: i32) -> (usize, usize, i32, i32) {
    fitted_grid(n, max_w, max_h)
}

/// Window-list size fitted to the available work area.
#[must_use]
pub fn list_fit(n: usize, max_w: i32, max_h: i32) -> (i32, i32) {
    fitted_list(n, max_w, max_h)
}

impl PreviewHost {
    /// Open the non-modal popup at `place`.
    pub fn open(
        &mut self,
        windows: &[AppWindow],
        place: Placement,
        list_mode: bool,
        dark: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.close();
        if windows.is_empty() {
            return Ok(());
        }
        register_class()?;
        let inst = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("NookSillPreviewWindow"),
                w!("NookSill preview"),
                WS_POPUP,
                place.x,
                place.y,
                place.width,
                place.height,
                None,
                None,
                Some(inst),
                None,
            )?
        };
        self.hwnd = Some(hwnd);
        let mut state = Box::new(HostState {
            cells: Vec::new(),
            list_mode,
            dark,
            hot: None,
            close_hot: None,
            ui: self.tx.clone(),
        });
        let count = windows.len().min(12);
        let pad = 4;
        for (i, win) in windows.iter().enumerate().take(count) {
            let mut rc = cell_rect(i, count, place.width, place.height, list_mode);
            rc.left += pad;
            rc.top += pad;
            rc.right -= pad;
            rc.bottom -= pad;
            let thumb_id = if list_mode {
                None
            } else {
                register_thumbnail(hwnd, win.hwnd, thumb_rect(rc, list_mode)).ok()
            };
            state.cells.push(Cell {
                hwnd: win.hwnd,
                title: win.title.clone(),
                rect: rc,
                close: close_rect(rc, list_mode),
                thumb: thumb_id,
            });
        }
        let ptr: *mut HostState = &raw mut *state;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        }
        self.state = Some(state);
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, true);
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }
        Ok(())
    }

    /// Move and resize the popup, reflowing cells and DWM thumbnails.
    pub fn set_placement(&mut self, place: Placement) {
        let Some(hwnd) = self.hwnd else { return };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                place.x,
                place.y,
                place.width,
                place.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        if let Some(state) = self.state.as_mut() {
            let count = state.cells.len();
            let list_mode = state.list_mode;
            let pad = 4;
            for (i, cell) in state.cells.iter_mut().enumerate() {
                let mut rc = cell_rect(i, count, place.width, place.height, list_mode);
                rc.left += pad;
                rc.top += pad;
                rc.right -= pad;
                rc.bottom -= pad;
                cell.rect = rc;
                cell.close = close_rect(rc, list_mode);
                if !list_mode {
                    if let Some(id) = cell.thumb {
                        let _ = update_thumbnail(id, thumb_rect(rc, list_mode));
                    }
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }

    /// Whether the pointer is inside the visible preview, with a small margin.
    #[must_use]
    pub fn contains_cursor(&self) -> bool {
        let Some(hwnd) = self.hwnd else { return false };
        window_rect(hwnd).is_some_and(|rc| {
            let (x, y) = cursor_pos();
            let (l, t, r, b) = rc;
            let m = 12;
            x >= l - m && x <= r + m && y >= t - m && y <= b + m
        })
    }

    /// Whether the host is currently visible.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.state.is_some()
    }

    /// Drain user actions. The dock loop owns all dismissal.
    pub fn drain(&self) -> Vec<PreviewEvent> {
        self.rx.try_iter().collect()
    }

    /// Destroy the popup and unregister every DWM thumbnail.
    pub fn close(&mut self) {
        if let Some(state) = self.state.take() {
            for cell in &state.cells {
                if let Some(thumb) = cell.thumb {
                    // SAFETY: the handle came from `DwmRegisterThumbnail` on this thread.
                    unsafe {
                        let _ = DwmUnregisterThumbnail(thumb);
                    }
                }
            }
        }
        if let Some(hwnd) = self.hwnd.take() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
        let _ = self.rx.try_iter().count();
    }
}

fn register_thumbnail(host: HWND, source: isize, rect: RECT) -> windows::core::Result<isize> {
    let src = HWND(source as *mut core::ffi::c_void);
    // SAFETY: both handles must be top-level windows; the dock and preview are.
    let id = unsafe { DwmRegisterThumbnail(host, src)? };
    update_thumbnail(id, rect)?;
    Ok(id)
}

fn update_thumbnail(id: isize, rect: RECT) -> windows::core::Result<()> {
    let props = DWM_THUMBNAIL_PROPERTIES {
        rcSource: RECT::default(),
        dwFlags: DWM_TNP_VISIBLE
            | DWM_TNP_RECTDESTINATION
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: rect,
        opacity: 255,
        fVisible: windows::core::BOOL(1),
        fSourceClientAreaOnly: windows::core::BOOL(0),
    };
    // SAFETY: `id` is live and `props` is a local value.
    unsafe { DwmUpdateThumbnailProperties(id, &props) }
}

fn register_class() -> Result<(), Box<dyn std::error::Error>> {
    let wc = WNDCLASSW {
        lpfnWndProc: Some(host_proc),
        hInstance: HINSTANCE(unsafe { GetModuleHandleW(None)? }.0),
        lpszClassName: w!("NookSillPreviewWindow"),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        ..Default::default()
    };
    // Duplicate registration after a class already exists is harmless.
    // SAFETY: the class struct lives through the call.
    unsafe {
        RegisterClassW(&raw const wc);
    }
    Ok(())
}

unsafe fn state_ptr(hwnd: HWND) -> *mut HostState {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostState }
}

/// Window procedure. Only the UI thread creates and messages this window.
///
/// # Safety
/// `hwnd` must be a preview host created by this module; messages must be
/// dispatched on the creating thread.
pub unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEMOVE => {
                let ptr = state_ptr(hwnd);
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let x = (lparam.0 as i32) & 0xffff;
                    let y = ((lparam.0 >> 16) as i32) & 0xffff;
                    let close_hot = hit_close(&state.cells, x, y);
                    let hot = hit_cell(&state.cells, x, y);
                    if close_hot != state.close_hot || hot != state.hot {
                        state.close_hot = close_hot;
                        state.hot = hot;
                        let _ = InvalidateRect(Some(hwnd), None, true);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = state_ptr(hwnd);
                if !ptr.is_null() {
                    let state = &*ptr;
                    let x = (lparam.0 as i32) & 0xffff;
                    let y = ((lparam.0 >> 16) as i32) & 0xffff;
                    let event = if let Some(i) = hit_close(&state.cells, x, y) {
                        Some(PreviewEvent::Close(state.cells[i].hwnd))
                    } else {
                        hit_cell(&state.cells, x, y)
                            .map(|i| state.cells[i].hwnd)
                            .map(PreviewEvent::Pick)
                    };
                    if let Some(event) = event {
                        let _ = state.ui.send(event);
                    }
                }
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                let ptr = state_ptr(hwnd);
                if !ptr.is_null() {
                    let state = &*ptr;
                    let x = (lparam.0 as i32) & 0xffff;
                    let y = ((lparam.0 >> 16) as i32) & 0xffff;
                    if let Some(i) = hit_cell(&state.cells, x, y) {
                        let target = state.cells[i].hwnd;
                        let _ = state.ui.send(PreviewEvent::Close(target));
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
                let hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
                let ptr = state_ptr(hwnd);
                if !ptr.is_null() {
                    let state = &*ptr;
                    paint_cells(
                        hdc,
                        &state.cells,
                        state.hot,
                        state.close_hot,
                        state.list_mode,
                        state.dark,
                    );
                }
                let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Screen rect for a window, used to place the preview near the dock.
#[must_use]
pub fn window_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT::default();
    // SAFETY: `rc` is a local out parameter.
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return None;
    }
    Some((rc.left, rc.top, rc.right, rc.bottom))
}

/// Current cursor in physical pixels.
#[must_use]
pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: `p` is a local out parameter.
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
