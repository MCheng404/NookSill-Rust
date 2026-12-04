//! Read the `Shell_NotifyIcon` cache written by the injected hook DLL.

use nooksill_core::i18n::t;
use nooksill_core::tray_cache::{TrayCache, TrayCacheEntry};
use nooksill_shm::Reader;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND, WIN32_ERROR};
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

use super::{TrayUiError, TrayUiIcon};
use crate::icon;
use crate::IconBitmap;

/// Build the panel snapshot from registered notification icons.
pub fn enumerate() -> Result<Vec<TrayUiIcon>, TrayUiError> {
    let entries = snapshot();
    let self_pid = std::process::id();
    let live: Vec<_> = entries
        .iter()
        .filter(|e| usable(e, self_pid) && (e.pid == 0 || valid(e)) && owner_alive(e))
        .collect();
    let icons = sorted(&live)
        .into_iter()
        .map(convert)
        .filter(|icon| !is_builtin_icon(icon))
        .collect::<Vec<_>>();
    if icons.is_empty() {
        return Err(TrayUiError::Empty);
    }
    Ok(icons)
}

/// The shared mapping first; the file snapshot only covers a hook that still
/// writes the old format.
fn snapshot() -> Vec<TrayCacheEntry> {
    Reader::open().map_or_else(|| TrayCache::read().entries, |reader| reader.snapshot())
}

/// A destroyed owner window keeps a dead registration visible; `IsWindow` rejects it.
fn owner_alive(entry: &TrayCacheEntry) -> bool {
    entry.owner_hwnd != 0
        && unsafe { IsWindow(Some(HWND(entry.owner_hwnd as *mut core::ffi::c_void))) }.as_bool()
}

/// Shell-owned registrations are the notification area's own indicators.
fn is_builtin_icon(icon: &TrayUiIcon) -> bool {
    super::is_system_icon(&icon.label, icon.exe.as_deref())
}

/// Registration order, with identity tie-breakers for equal stamps.
fn sorted<'a>(entries: &[&'a TrayCacheEntry]) -> Vec<&'a TrayCacheEntry> {
    let mut out = entries.to_vec();
    out.sort_by_key(|e| (e.stamp, e.owner_hwnd, e.callback_id));
    out
}

/// Current snapshot sequence, used to schedule automatic panel refreshes.
#[must_use]
pub fn sequence() -> u64 {
    Reader::open().map_or_else(
        || TrayCache::read_sequence().unwrap_or(0),
        |reader| reader.sequence(),
    )
}

fn usable(entry: &TrayCacheEntry, self_pid: u32) -> bool {
    // A registration without pixels or callback still belongs in the panel:
    // the painter shows a placeholder, and the action simply does nothing.
    entry.used != 0 && entry.pid != self_pid && entry.owner_hwnd != 0
}

fn process_live(opened: bool, query_ok: bool, code: u32, error: WIN32_ERROR) -> bool {
    if !opened {
        // Protected processes deny the query handle but are still running.
        return error == ERROR_ACCESS_DENIED;
    }
    query_ok && code == 259
}

fn valid(entry: &TrayCacheEntry) -> bool {
    if entry.pid == 0 {
        return true;
    }
    // SAFETY: PROCESS_QUERY_LIMITED_INFORMATION grants only a query handle;
    // the handle is closed immediately after the check.
    let Ok(process) = (unsafe {
        windows::Win32::System::Threading::OpenProcess(
            windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            entry.pid,
        )
    }) else {
        return process_live(false, false, 0, unsafe {
            windows::Win32::Foundation::GetLastError()
        });
    };
    let mut code = 0_u32;
    let queried =
        unsafe { windows::Win32::System::Threading::GetExitCodeProcess(process, &raw mut code) }
            .is_ok();
    // SAFETY: `process` was opened above and is not used afterwards.
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(process);
    }
    process_live(true, queried, code, WIN32_ERROR(0))
}

fn utf16(values: &[u16], len: u32) -> String {
    let end = (len as usize).min(values.len());
    String::from_utf16_lossy(&values[..end])
}

/// A tooltip is optional in `NOTIFYICONDATA`; keep the tile labelled anyway.
fn fallback_label(exe: Option<&str>) -> String {
    exe.and_then(|path| Path::new(path).file_stem())
        .map(|stem| stem.to_string_lossy().trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| t("System tray").to_owned())
}

fn convert(entry: &TrayCacheEntry) -> TrayUiIcon {
    let exe = (entry.exe_len > 0).then(|| utf16(&entry.exe, entry.exe_len));
    let mut label = utf16(&entry.label, entry.label_len);
    if label.trim().is_empty() {
        label = fallback_label(exe.as_deref());
    }
    let bitmap = if entry.width > 0 {
        Some(IconBitmap {
            width: entry.width,
            height: entry.height,
            rgba: entry.rgba.to_vec(),
        })
    } else {
        // A 32-bit app or a registration made before injection has no
        // captured pixels; the executable still has a usable icon.
        exe.as_deref()
            .and_then(icon::shell_icon)
            .map(|bitmap| icon::scale_to(bitmap, 32))
    };
    TrayUiIcon {
        label,
        pid: entry.pid,
        exe,
        bitmap,
        owner_hwnd: entry.owner_hwnd,
        callback_id: entry.callback_id,
        callback_message: entry.callback_message,
        aumid: app_id_of(entry.owner_hwnd),
        rect: (0, 0, 0, 0),
    }
}

fn app_id_of(owner: u64) -> Option<String> {
    if owner == 0 {
        return None;
    }
    let hwnd = windows::Win32::Foundation::HWND(owner as *mut core::ffi::c_void);
    crate::taskbar_apps::app_id_of_window(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nooksill_core::tray_cache::MAX_TRAY_ICONS;

    #[test]
    fn the_snapshot_never_exceeds_the_slot_count() {
        assert!(snapshot().len() <= MAX_TRAY_ICONS);
    }

    #[test]
    fn the_sequence_is_readable_with_or_without_a_mapping() {
        let _ = sequence();
    }

    #[test]
    fn empty_tooltip_falls_back_to_executable_stem() {
        assert_eq!(fallback_label(Some(r"C:\Program Files\QQ\QQ.exe")), "QQ");
        assert_eq!(fallback_label(Some("D:/apps/tool.exe")), "tool");
        assert_eq!(fallback_label(None), t("System tray"));
    }

    #[test]
    fn snapshot_order_follows_registration_stamp() {
        let later = TrayCacheEntry {
            stamp: 2,
            callback_id: 9,
            ..TrayCacheEntry::default()
        };
        let earlier = TrayCacheEntry {
            stamp: 1,
            callback_id: 7,
            ..TrayCacheEntry::default()
        };
        let entries = [&later, &earlier];
        let sorted = sorted(&entries);
        assert_eq!(sorted[0].callback_id, 7);
        assert_eq!(sorted[1].callback_id, 9);
    }

    #[test]
    fn dock_does_not_list_its_own_tray_icon() {
        let self_pid = std::process::id();
        let mut entry = TrayCacheEntry {
            used: 1,
            pid: self_pid,
            owner_hwnd: 1,
            callback_message: 0x0800,
            width: 48,
            ..TrayCacheEntry::default()
        };
        assert!(!usable(&entry, self_pid));
        entry.pid = self_pid.wrapping_add(1);
        assert!(usable(&entry, self_pid));
    }

    #[test]
    fn registrations_without_pixels_remain_visible() {
        let entry = TrayCacheEntry {
            used: 1,
            pid: std::process::id().wrapping_add(1),
            owner_hwnd: 1,
            ..TrayCacheEntry::default()
        };
        assert!(usable(&entry, std::process::id()));
        assert!(convert(&entry).bitmap.is_none());
    }

    #[test]
    fn shell_owned_icons_are_builtin() {
        let mut icon = TrayUiIcon {
            label: "扬声器: 62%".to_owned(),
            pid: 10068,
            exe: Some(r"C:\WINDOWS\Explorer.EXE".to_owned()),
            bitmap: None,
            owner_hwnd: 1,
            callback_id: 1,
            callback_message: 0x0800,
            aumid: None,
            rect: (0, 0, 0, 0),
        };
        assert!(is_builtin_icon(&icon));
        icon.exe = Some(r"C:\Windows\System32\ShellExperienceHost.exe".to_owned());
        assert!(is_builtin_icon(&icon));
        icon.exe = Some(r"E:\Program Files\Clash Verge\clash-verge.exe".to_owned());
        icon.label = "Clash Verge 2.5.10".to_owned();
        assert!(!is_builtin_icon(&icon));
        icon.exe = None;
        assert!(!is_builtin_icon(&icon));
    }

    #[test]
    fn protected_process_is_treated_as_live() {
        assert!(process_live(false, false, 0, ERROR_ACCESS_DENIED));
        assert!(!process_live(false, false, 0, WIN32_ERROR(0)));
        assert!(process_live(true, true, 259, WIN32_ERROR(0)));
        assert!(!process_live(true, true, 0, WIN32_ERROR(0)));
        assert!(!process_live(true, false, 259, WIN32_ERROR(0)));
    }

    #[test]
    fn a_destroyed_owner_window_is_dropped() {
        let mut entry = TrayCacheEntry {
            used: 1,
            pid: 1,
            owner_hwnd: 0,
            ..TrayCacheEntry::default()
        };
        assert!(!owner_alive(&entry));
        entry.owner_hwnd = 0xDEAD_BEEF;
        assert!(!owner_alive(&entry));
    }
}
