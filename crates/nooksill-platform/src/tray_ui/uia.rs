//! Read-only UI Automation discovery of visible notification icons.
//!
//! The hook snapshot only contains registrations seen after injection. UIA can
//! see existing icons currently represented in the notification area. Hidden
//! overflow icons have no UI until the user opens the flyout, so this module
//! never clicks the taskbar chevron (see ADR-169).

use std::mem::size_of;
use std::path::Path;

use windows::core::{w, BOOL};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Variant::VARIANT as WinVariant;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationElementArray,
    TreeScope_Descendants, UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_ProcessIdPropertyId, UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetSystemMetrics, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GW_OWNER, SM_CXSCREEN,
};

use super::{TrayUiError, TrayUiIcon};
use crate::taskbar_apps::TaskbarApp;

/// Icons currently represented in the notification area.
pub fn discover(apps: &[TaskbarApp]) -> Result<Vec<TrayUiIcon>, TrayUiError> {
    crate::win::ensure_com();
    let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }
        .map_err(|_| TrayUiError::Unavailable)?;
    let taskbar =
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.map_err(|_| TrayUiError::Unavailable)?;
    let root = unsafe { uia.ElementFromHandle(taskbar) }.map_err(|_| TrayUiError::Unavailable)?;
    let buttons = buttons_of(&uia, &root)?;
    // The notification area sits at the right end of the taskbar; window
    // buttons share the control type and would otherwise pass as tray icons.
    let screen = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
    let tray_left = screen * 3 / 4;
    let mut icons = Vec::new();
    for i in 0..unsafe { buttons.Length() }.unwrap_or(0) {
        let Ok(el) = (unsafe { buttons.GetElement(i) }) else {
            continue;
        };
        let name = prop(&el, UIA_NamePropertyId);
        if !super::is_system_icon(&name, None) && is_tray_icon(&el) {
            let icon = convert(&el, apps);
            // An unresolved button is a Shell status control, not an app icon.
            if icon.exe.is_some() && icon.rect.0 + icon.rect.2 >= tray_left {
                icons.push(icon);
            }
        }
    }
    Ok(icons)
}

fn buttons_of(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Result<IUIAutomationElementArray, TrayUiError> {
    let kind = WinVariant::from(UIA_ButtonControlTypeId.0);
    let condition = unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind) }
        .map_err(|_| TrayUiError::Unavailable)?;
    unsafe { root.FindAll(TreeScope_Descendants, &condition) }.map_err(|_| TrayUiError::Unavailable)
}

/// Notification icons are taskbar buttons that are not a Shell status control.
///
/// The old test also required an empty class name and AutomationId, which was
/// true for the Win10 toolbar but drops every icon on Win11: the tray is XAML
/// there and carries both. `discover` still discards anything whose owner is
/// the shell itself, so the wider test cannot pull in the Start button.
fn is_tray_icon(el: &IUIAutomationElement) -> bool {
    let name = prop(el, UIA_NamePropertyId);
    !name.is_empty() && !name.eq_ignore_ascii_case("Icon_ToolTip")
}

fn convert(el: &IUIAutomationElement, apps: &[TaskbarApp]) -> TrayUiIcon {
    let label = prop(el, UIA_NamePropertyId)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let uia_pid = prop(el, UIA_ProcessIdPropertyId)
        .parse::<u32>()
        .unwrap_or(0);
    let uia_exe = crate::app_window::exe_of_pid(uia_pid);
    let (mut pid, mut exe, mut bitmap) = if uia_exe.as_deref().is_some_and(is_shell_exe) {
        (0, None, None)
    } else {
        (uia_pid, uia_exe, None)
    };
    if exe.is_none() {
        if let Some(app) = app_for_label(apps, &label) {
            pid = app.pid;
            exe = app.exe.clone();
            bitmap = app.bitmap.clone();
        }
    }
    if exe.is_none() {
        (pid, exe) = window_for_label(&label).unwrap_or((0, None));
    }
    if exe.is_none() {
        (pid, exe) = process_for_label(&label).unwrap_or((0, None));
    }
    if bitmap.is_none() {
        bitmap = exe
            .as_deref()
            .and_then(crate::icon::shell_icon)
            .map(|bitmap| crate::icon::scale_to(bitmap, 32));
    }
    TrayUiIcon {
        label,
        pid,
        exe,
        bitmap,
        owner_hwnd: 0,
        callback_id: 0,
        callback_message: 0,
        aumid: None,
        rect: parse_rect(&prop(el, UIA_BoundingRectanglePropertyId)),
    }
}

fn app_for_label<'a>(apps: &'a [TaskbarApp], label: &str) -> Option<&'a TaskbarApp> {
    apps.iter()
        .find(|app| titles_match(app.display_label(), label))
}

fn process_for_label(label: &str) -> Option<(u32, Option<String>)> {
    let key = normalize_label(label);
    if key.is_empty() {
        return None;
    }
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = None;
    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = String::from_utf16_lossy(&entry.szExeFile)
                    .trim_end_matches('\0')
                    .to_owned();
                let stem = Path::new(&name)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_default();
                if process_matches(&key, &stem) {
                    let pid = entry.th32ProcessID;
                    let exe = crate::app_window::exe_of_pid(pid);
                    if !exe.as_deref().is_some_and(is_shell_exe) {
                        found = Some((pid, exe));
                        break;
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found
}

fn normalize_label(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn process_matches(key: &str, stem: &str) -> bool {
    let stem = normalize_label(stem);
    if key == stem {
        return true;
    }
    if key == "微信" || key == "wechat" {
        return stem.contains("weixin") || stem.contains("wechat");
    }
    (key.len() >= 4 && stem.contains(key)) || (stem.len() >= 4 && key.contains(&stem))
}

fn is_shell_exe(exe: &str) -> bool {
    Path::new(exe).file_name().is_some_and(|name| {
        ["explorer.exe", "shellexperiencehost.exe"]
            .iter()
            .any(|shell| name.eq_ignore_ascii_case(shell))
    })
}

/// Find the application window behind a tooltip such as "WeChat - 2 new mails".
fn window_for_label(label: &str) -> Option<(u32, Option<String>)> {
    let key = label_key(label);
    if key.is_empty() {
        return None;
    }
    struct Find<'a> {
        key: &'a str,
        found: Option<(u32, Option<String>)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points at the stack-local `ctx` for this call.
        let ctx = unsafe { &mut *(lparam.0 as *mut Find<'_>) };
        let ownerless = unsafe { GetWindow(hwnd, GW_OWNER) }
            .unwrap_or_default()
            .0
            .is_null();
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || !ownerless {
            return BOOL(1);
        }
        let mut buf = [0_u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        if len == 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..len]);
        if !titles_match(&title, ctx.key) {
            return BOOL(1);
        }
        let mut pid = 0_u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        let exe = crate::app_window::exe_of_pid(pid);
        if exe.as_deref().is_some_and(is_shell_exe) {
            return BOOL(1);
        }
        ctx.found = Some((pid, exe));
        BOOL(0)
    }
    let mut ctx = Find {
        key: &key,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut ctx) as isize));
    }
    ctx.found
}

fn label_key(label: &str) -> String {
    label
        .lines()
        .next()
        .unwrap_or_default()
        .split(" - ")
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn titles_match(title: &str, key: &str) -> bool {
    title.eq_ignore_ascii_case(key)
        || title.to_lowercase().contains(&key.to_lowercase())
        || (key.len() >= 4 && key.to_lowercase().contains(&title.to_lowercase()))
}

/// UIA exposes rectangles as `left;top;width;height`.
fn parse_rect(value: &str) -> (i32, i32, i32, i32) {
    let mut parts = value
        .split([',', ';'])
        .filter_map(|part| part.trim().parse::<i32>().ok());
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(x), Some(y), Some(w), Some(h)) => (x, y, w, h),
        _ => (0, 0, 0, 0),
    }
}

fn prop(el: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    unsafe { el.GetCurrentPropertyValue(id) }
        .map(|value| value.to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_rect_uses_semicolons() {
        assert_eq!(parse_rect("1254; 0; 32; 38"), (1254, 0, 32, 38));
        assert_eq!(parse_rect(""), (0, 0, 0, 0));
    }

    #[test]
    fn tooltip_label_matches_an_application_window() {
        assert_eq!(
            label_key("Clash Verge 2.5.10\n系统代理: on"),
            "Clash Verge 2.5.10"
        );
        assert!(titles_match("微信", "微信"));
        assert!(titles_match("Clash Verge", "Clash Verge 2.5.10"));
        assert!(!titles_match("WorkBuddy", "微信"));
    }

    #[test]
    fn shell_processes_are_not_used_as_icon_sources() {
        assert!(is_shell_exe("C:\\Windows\\explorer.exe"));
        assert!(!is_shell_exe("E:\\Apps\\Weixin.exe"));
    }

    #[test]
    fn process_names_match_tooltip_labels() {
        assert!(process_matches("wechat", "Weixin"));
        assert!(process_matches("clashverge2510", "clash-verge"));
        assert!(!process_matches("设置", "SystemSettings"));
    }
}
