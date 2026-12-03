//! System-tray discovery for the tray widget panel.
//!
//! The injected `Shell_NotifyIconW` hook records registrations seen after it
//! starts. UI Automation supplements icons that were registered earlier and
//! live in the notification area or its overflow flyout. No UIA Invoke or
//! taskbar screenshot is used (see ADR-149 and ADR-165).

use nooksill_core::i18n::t;
use std::path::Path;
use std::sync::Once;
use windows::core::w;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    RegisterWindowMessageW, SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG,
};

pub mod action;
pub mod cache;
pub mod legacy;
pub mod native_menu;
pub mod registry;
pub mod uia;

static REFRESH_ONCE: Once = Once::new();

/// Ask top-level windows to re-register notification icons via TaskbarCreated.
pub fn refresh() {
    REFRESH_ONCE.call_once(|| {
        let msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if msg == 0 {
            return;
        }
        let mut result = 0_usize;
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                msg,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                1000,
                Some(&raw mut result),
            );
        }
    });
}

/// Shell-owned registrations are the notification area's own indicators.
pub(crate) fn is_system_icon(_label: &str, exe: Option<&str>) -> bool {
    exe.map(Path::new)
        .and_then(|path| path.file_name())
        .is_some_and(|name| {
            ["explorer.exe", "shellexperiencehost.exe"]
                .iter()
                .any(|shell| name.eq_ignore_ascii_case(shell))
        })
}

/// One tray icon shown by the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayUiIcon {
    /// Tooltip from the registration, or a fallback name from the owner EXE.
    pub label: String,
    /// Owning process id.
    pub pid: u32,
    /// Owning executable, resolved from `pid`.
    pub exe: Option<String>,
    /// Icon pixels from the hook cache, straight alpha.
    pub bitmap: Option<crate::IconBitmap>,
    /// Window that receives `Shell_NotifyIcon` callback messages.
    pub owner_hwnd: u64,
    /// `wParam` passed with tray callback messages.
    pub callback_id: u32,
    /// Application-defined tray callback message.
    pub callback_message: u32,
    /// Application User Model ID when the owning window exposes one.
    pub aumid: Option<String>,
    /// Screen rect for UIA-discovered icons without callback data.
    pub rect: (i32, i32, i32, i32),
}

/// Hook registrations plus read-only UIA discovery, de-duplicated.
pub fn enumerate() -> Result<Vec<TrayUiIcon>, TrayUiError> {
    refresh();
    let mut icons = cache::enumerate().unwrap_or_default();
    // Toolbar read works on Windows 10 and on Win11 builds that still expose
    // the notification toolbars; registry is the fallback for newer builds.
    let mut found = legacy::discover().unwrap_or_default();
    if found.is_empty() {
        found = registry::discover().unwrap_or_default();
    }
    for found in found {
        if !icons.iter().any(|known| same(known, &found)) {
            icons.push(found);
        }
    }
    if icons.is_empty() {
        Err(TrayUiError::Empty)
    } else {
        Ok(icons)
    }
}

fn same(a: &TrayUiIcon, b: &TrayUiIcon) -> bool {
    if a.owner_hwnd != 0 && a.owner_hwnd == b.owner_hwnd && a.callback_id == b.callback_id {
        return true;
    }
    if a.exe
        .as_deref()
        .zip(b.exe.as_deref())
        .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
    {
        return true;
    }
    if a.aumid
        .as_deref()
        .zip(b.aumid.as_deref())
        .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
    {
        return true;
    }
    a.exe
        .as_deref()
        .zip(b.exe.as_deref())
        .is_some_and(|(x, y)| {
            Path::new(x)
                .file_name()
                .zip(Path::new(y).file_name())
                .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
        })
}

/// Failed to read or act on the system tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TrayUiError {
    /// The shared icon snapshot could not be read.
    #[error("{}", t("The system tray is unavailable"))]
    Unavailable,
    /// No registered notification icons in the snapshot.
    #[error("{}", t("No system tray icons found"))]
    Empty,
    /// The owning process could not be opened.
    #[error("{}", t("Could not end the process"))]
    Terminate,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_executables_are_system_icons() {
        assert!(is_system_icon(
            "扬声器: 80%",
            Some("C:\\Windows\\explorer.exe")
        ));
        assert!(is_system_icon(
            "任意",
            Some("C:\\Windows\\System32\\ShellExperienceHost.exe")
        ));
        assert!(!is_system_icon("扬声器: 80%", None));
        assert!(!is_system_icon(
            "Clash Verge 2.5.10",
            Some("E:\\Apps\\clash-verge.exe")
        ));
    }

    #[test]
    fn tooltip_status_does_not_create_a_duplicate() {
        let mut a = TrayUiIcon {
            label: "Clash Verge 2.5.10\n系统代理: on".to_owned(),
            pid: 1,
            exe: None,
            bitmap: None,
            owner_hwnd: 1,
            callback_id: 2,
            callback_message: 0,
            aumid: None,
            rect: (0, 0, 0, 0),
        };
        let b = TrayUiIcon {
            label: "Clash Verge 2.5.10".to_owned(),
            ..a.clone()
        };
        assert!(same(&a, &b));
        a.label = "Clash Verge 2.5.9".to_owned();
        a.callback_id = 3;
        assert!(!same(&a, &b));
    }

    #[test]
    fn one_program_keeps_one_registry_entry() {
        let a = TrayUiIcon {
            label: "Clash Verge 2.5.10".to_owned(),
            pid: 1,
            exe: Some("E:\\Apps\\clash-verge.exe".to_owned()),
            bitmap: None,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: None,
            rect: (0, 0, 0, 0),
        };
        let b = TrayUiIcon {
            label: "Clash Verge 2.5.1".to_owned(),
            exe: Some("C:\\Program Files\\Clash Verge\\clash-verge.exe".to_owned()),
            ..a.clone()
        };
        assert!(same(&a, &b));
    }

    #[test]
    fn app_id_is_a_dedupe_tier() {
        let a = TrayUiIcon {
            label: "A".to_owned(),
            pid: 1,
            exe: Some("E:\\Apps\\one.exe".to_owned()),
            bitmap: None,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: Some("Company.App".to_owned()),
            rect: (0, 0, 0, 0),
        };
        let b = TrayUiIcon {
            label: "B".to_owned(),
            exe: Some("C:\\Program Files\\two.exe".to_owned()),
            aumid: Some("company.app".to_owned()),
            ..a.clone()
        };
        assert!(same(&a, &b));
    }
}
