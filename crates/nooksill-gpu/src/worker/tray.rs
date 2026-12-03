//! One-shot worker for the blocking tray enumeration.

use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

use nooksill_platform::taskbar_apps::TaskbarApp;
use nooksill_platform::tray_ui::TrayUiIcon;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::WM_APP_WAKE;

/// Result of one enumeration.
#[derive(Debug)]
pub struct TrayList {
    pub icons: Vec<TrayUiIcon>,
    pub apps: Vec<TaskbarApp>,
    pub error: Option<String>,
}

/// Handle to an in-flight enumeration.
#[derive(Debug)]
pub struct TrayLoader {
    rx: Receiver<TrayList>,
    /// Kept alive so the worker has a stable place to post its result.
    _thread: JoinHandle<()>,
}

impl TrayLoader {
    /// Start an enumeration on a worker thread.
    pub fn spawn(hwnd: HWND) -> std::io::Result<Self> {
        let raw_hwnd = hwnd.0 as isize;
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("nooksill-tray".to_owned())
            .spawn(move || {
                let apps = nooksill_platform::taskbar_apps::enumerate().unwrap_or_default();
                let result = match nooksill_platform::tray_ui::enumerate() {
                    Ok(icons) => TrayList {
                        icons,
                        apps,
                        error: None,
                    },
                    Err(e) => TrayList {
                        icons: Vec::new(),
                        apps,
                        error: Some(e.to_string()),
                    },
                };
                let _ = tx.send(result);
                // SAFETY: a destroyed hwnd only makes PostMessageW fail.
                unsafe {
                    let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
                    let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
                }
            })?;
        Ok(Self {
            rx,
            _thread: thread,
        })
    }

    /// Take the result without blocking.
    #[must_use]
    pub fn try_take(&self) -> Option<TrayList> {
        self.rx.try_recv().ok()
    }
}
