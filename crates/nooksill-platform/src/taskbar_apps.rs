//! Read-only view of taskbar application buttons.
//!
//! The source is the visible top-level windows Windows puts on the taskbar,
//! not UI Automation. Window enumeration sees 32-bit apps from a 64-bit dock
//! and keeps the real owner HWND for activation.
//!
//! No screenshots, UIA invocation or synthetic mouse input are used.

use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PropVariantToString;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

use crate::icon::{self, IconBitmap};
use crate::tray_ui::TrayUiError;

/// One running application shown as a taskbar button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskbarApp {
    /// Explicit AppUserModelID, or the executable path when none is published.
    pub aid: String,
    /// Window title, optionally followed by a running-window count.
    pub name: String,
    /// Owning process, used for the executable and its icon.
    pub pid: u32,
    /// First visible top-level window of this application.
    pub hwnd: isize,
    /// Resolved executable path, used for the icon and activation fallback.
    pub exe: Option<String>,
    /// 32px executable icon, if one could be extracted.
    pub bitmap: Option<IconBitmap>,
}

impl TaskbarApp {
    /// Short label for the panel; taskbar suffixes add no useful information.
    #[must_use]
    pub fn display_label(&self) -> &str {
        short_name(&self.name)
    }
}

/// Read the current taskbar application buttons.
pub fn enumerate() -> Result<Vec<TaskbarApp>, TrayUiError> {
    struct Find {
        self_pid: u32,
        apps: Vec<TaskbarApp>,
        counts: Vec<usize>,
        index: HashMap<String, usize>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points at the stack-local collector for this call.
        let ctx = unsafe { &mut *(lparam.0 as *mut Find) };
        if !is_candidate(hwnd, ctx.self_pid) {
            return BOOL(1);
        }
        let mut pid = 0_u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        if pid == 0 {
            return BOOL(1);
        }
        let title = window_text(hwnd);
        let exe = crate::app_window::exe_of_pid(pid);
        let aid = app_id_of_window(hwnd).filter(|id| !id.is_empty());
        let key = aid
            .clone()
            .or_else(|| exe.clone())
            .unwrap_or_else(|| title.clone())
            .to_lowercase();
        if key.is_empty() {
            return BOOL(1);
        }
        if let Some(&slot) = ctx.index.get(&key) {
            ctx.counts[slot] += 1;
            let label = short_name(&ctx.apps[slot].name).to_owned();
            ctx.apps[slot].name = format!("{label} - {} running windows", ctx.counts[slot]);
            return BOOL(1);
        }
        let bitmap = exe
            .as_deref()
            .and_then(icon::shell_icon)
            .map(|bitmap| icon::scale_to(bitmap, 32));
        let slot = ctx.apps.len();
        ctx.index.insert(key, slot);
        ctx.counts.push(1);
        ctx.apps.push(TaskbarApp {
            aid: aid.unwrap_or_else(|| exe.clone().unwrap_or_default()),
            name: title,
            pid,
            hwnd: hwnd.0 as isize,
            exe,
            bitmap,
        });
        BOOL(1)
    }

    let mut ctx = Find {
        self_pid: std::process::id(),
        apps: Vec::new(),
        counts: Vec::new(),
        index: HashMap::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut ctx) as isize));
    }
    if ctx.apps.is_empty() {
        Err(TrayUiError::Empty)
    } else {
        Ok(ctx.apps)
    }
}

fn short_name(name: &str) -> &str {
    name.split(" - ").next().unwrap_or(name)
}

fn is_candidate(hwnd: HWND, self_pid: u32) -> bool {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return false;
    }
    if !unsafe { GetWindow(hwnd, GW_OWNER) }
        .unwrap_or_default()
        .0
        .is_null()
    {
        return false;
    }
    let mut pid = 0_u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 || pid == self_pid {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & WS_EX_TOOLWINDOW.0 != 0 {
        return false;
    }
    let class = window_class(hwnd).to_ascii_lowercase();
    let excluded = [
        "shell_traywnd",
        "shell_secondarytraywnd",
        "progman",
        "workerw",
        "traynotifywnd",
        "syspager",
        "toolbarwindow32",
        "mstasklistwclass",
        "notifyiconoverflowwindow",
        "tooltips_window32",
        "msctfime ui",
        "default ime",
        "#32768",
    ];
    if excluded.iter().any(|name| class == *name) {
        return false;
    }
    let title = window_text(hwnd);
    if title.is_empty() || title.eq_ignore_ascii_case("Program Manager") {
        return false;
    }
    !cloaked(hwnd)
}

fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0_u32;
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut value).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    ok.is_ok() && value != 0
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = [0_u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
        .trim()
        .to_owned()
}

fn window_class(hwnd: HWND) -> String {
    let mut buf = [0_u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

/// Explicit window AppUserModelID, or `None` for system-assigned IDs.
pub(crate) fn app_id_of_window(hwnd: HWND) -> Option<String> {
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.ok()?;
    let mut buf = [0_u16; 256];
    unsafe { PropVariantToString(&value, &mut buf) }.ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_label_drops_the_running_window_suffix() {
        let app = TaskbarApp {
            aid: "MSEdge".to_owned(),
            name: "Microsoft Edge - 2 running windows".to_owned(),
            pid: 1,
            hwnd: 0,
            exe: None,
            bitmap: None,
        };
        assert_eq!(app.display_label(), "Microsoft Edge");
    }
}
