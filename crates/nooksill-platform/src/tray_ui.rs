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
    // UIA sees what the shell currently shows, including icons whose owner the
    // hook never reached. Those elements belong to explorer rather than to the
    // owning application, so they can only sharpen a label, never add a row.
    let apps = crate::taskbar_apps::enumerate().unwrap_or_default();
    for found in uia::discover(&apps).unwrap_or_default() {
        let Some(known) = icons
            .iter_mut()
            .find(|known| same(known, &found) || label_matches(known, &found))
        else {
            continue;
        };
        if prefers(&found.label, &known.label, known.exe.as_deref()) {
            known.label = found.label.clone();
        }
    }
    if icons.is_empty() {
        Err(TrayUiError::Empty)
    } else {
        Ok(icons)
    }
}

/// Whether two rows describe the same icon by the first line of their label.
fn label_matches(a: &TrayUiIcon, b: &TrayUiIcon) -> bool {
    let key = |label: &str| {
        label
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    };
    let wanted = key(&a.label);
    !wanted.is_empty() && wanted == key(&b.label)
}

/// Whether `candidate` is a better display label than `current`.
///
/// The hook falls back to the owner EXE when a registration carries no tooltip,
/// and that is the weakest label the panel can show; anything the shell
/// actually displays wins over it. Both the full path, the file name and the
/// file stem count as that fallback, because the sources disagree on which one
/// they store.
fn prefers(candidate: &str, current: &str, exe: Option<&str>) -> bool {
    if candidate.trim().is_empty() {
        return false;
    }
    if current.trim().is_empty() {
        return true;
    }
    let Some(path) = exe else {
        return false;
    };
    if current.eq_ignore_ascii_case(path) {
        return true;
    }
    let Some(name) = Path::new(path).file_name() else {
        return false;
    };
    let name = name.to_string_lossy();
    current.eq_ignore_ascii_case(&name)
        || Path::new(&*name)
            .file_stem()
            .is_some_and(|stem| current.eq_ignore_ascii_case(&stem.to_string_lossy()))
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
    #[test]
    fn a_label_match_ignores_tooltip_tail_and_case() {
        let a = TrayUiIcon {
            label: "Clash Verge 2.5.10
系统代理: on"
                .to_owned(),
            pid: 1,
            exe: None,
            bitmap: None,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: None,
            rect: (0, 0, 0, 0),
        };
        let mut b = a.clone();
        b.label = "clash verge 2.5.10".to_owned();
        assert!(super::label_matches(&a, &b));
        b.label = "Clash Verge 2.5.9".to_owned();
        assert!(!super::label_matches(&a, &b));
    }

    #[test]
    fn a_shell_name_beats_an_exe_stem() {
        assert!(super::prefers(
            "Clash Verge",
            "clash-verge.exe",
            Some(r"C:\a\clash-verge.exe")
        ));
        assert!(super::prefers(
            "WeChat",
            "WeChat.exe",
            Some(r"E:\Tencent\WeChat.exe")
        ));
    }

    #[test]
    fn an_empty_or_missing_candidate_never_wins() {
        assert!(!super::prefers(
            "",
            "clash-verge.exe",
            Some(r"C:\a\clash-verge.exe")
        ));
        assert!(!super::prefers("   ", "Clash Verge", None));
    }

    #[test]
    fn an_existing_tooltip_is_kept() {
        assert!(!super::prefers(
            "Clash",
            "Clash Verge 2.5.10",
            Some(r"C:\a\clash.exe")
        ));
        assert!(super::prefers("Clash Verge", "", Some(r"C:\a\clash.exe")));
    }

    use super::*;

    #[test]
    fn shell_executables_are_system_icons() {
        assert!(is_system_icon(
            "扬声器: 80%",
            Some(r"C:\\Windows\\explorer.exe")
        ));
        assert!(is_system_icon(
            "任意",
            Some(r"C:\\Windows\\System32\\ShellExperienceHost.exe")
        ));
        assert!(!is_system_icon("扬声器: 80%", None));
        assert!(!is_system_icon(
            "Clash Verge 2.5.10",
            Some(r"E:\\Apps\\clash-verge.exe")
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
