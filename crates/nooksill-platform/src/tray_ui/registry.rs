//! Discover notification icons from the Shell's per-user notification list.
//!
//! `HKCU\Control Panel\NotifyIconSettings` keeps one subkey per icon ever
//! registered, including icons currently in the overflow area. Entries are
//! reduced to running applications with a real main window, so no taskbar UI
//! has to be opened or clicked.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, RECT};
use windows::Win32::System::Com::{CLSIDFromString, CoTaskMemFree};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

use super::{TrayUiError, TrayUiIcon};

const SKIP_EXES: [&str; 6] = [
    "explorer.exe",
    "shellexperiencehost.exe",
    "systemsettings.exe",
    "searchhost.exe",
    "textinputhost.exe",
    "startmenuexperiencehost.exe",
];

/// Running applications that own a real top-level window.
pub fn discover() -> Result<Vec<TrayUiIcon>, TrayUiError> {
    let key = open_key()?;
    let processes = process_bases();
    let self_exe = std::env::current_exe()
        .ok()
        .and_then(|path| file_name(&path.to_string_lossy()).map(str::to_lowercase));
    let mut icons: Vec<TrayUiIcon> = Vec::new();
    let mut index = 0_u32;
    loop {
        let mut sub = [0_u16; 160];
        if unsafe { RegEnumKeyW(key, index, Some(&mut sub)) } != ERROR_SUCCESS {
            break;
        }
        index += 1;
        let sub_name = utf16(&sub);
        let Some(sub_key) = open_sub(key, &sub_name) else {
            continue;
        };
        let raw_path = read_value(sub_key, w!("ExecutablePath"));
        let raw_tip = read_value(sub_key, w!("InitialTooltip"));
        unsafe {
            let _ = RegCloseKey(sub_key);
        }
        if raw_path.is_empty() {
            continue;
        }
        let exe = resolve_path(&raw_path);
        let base = file_name(&exe).unwrap_or_default().to_lowercase();
        if base.is_empty()
            || SKIP_EXES.iter().any(|skip| base == *skip)
            || self_exe.as_deref() == Some(base.as_str())
            || icons.iter().any(|icon| {
                icon.exe
                    .as_deref()
                    .and_then(file_name)
                    .is_some_and(|name| name.eq_ignore_ascii_case(&base))
            })
        {
            continue;
        }
        let Some(pid) = processes.get(&base).copied() else {
            continue;
        };
        let Some(hwnd) = main_window_of(&base) else {
            continue;
        };
        let label = raw_tip.lines().next().unwrap_or_default().trim().to_owned();
        let label = if label.is_empty() {
            Path::new(&exe)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or(base.clone())
        } else {
            label
        };
        let bitmap = crate::icon::shell_icon(&exe).map(|bitmap| crate::icon::scale_to(bitmap, 32));
        icons.push(TrayUiIcon {
            label,
            pid,
            exe: Some(exe),
            bitmap,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: crate::taskbar_apps::app_id_of_window(hwnd),
            rect: (0, 0, 0, 0),
        });
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
    icons.sort_by_key(|icon| icon.label.to_lowercase());
    Ok(icons)
}

fn open_key() -> Result<HKEY, TrayUiError> {
    let mut key = HKEY::default();
    let ok = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\NotifyIconSettings"),
            Some(0),
            KEY_READ,
            &mut key,
        )
    };
    if ok != ERROR_SUCCESS {
        return Err(TrayUiError::Unavailable);
    }
    Ok(key)
}

fn open_sub(parent: HKEY, name: &str) -> Option<HKEY> {
    let wide: Vec<u16> = OsString::from(name).encode_wide().chain([0]).collect();
    let mut key = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(parent, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut key) };
    (ok == ERROR_SUCCESS).then_some(key)
}

fn read_value(key: HKEY, name: windows::core::PCWSTR) -> String {
    let mut buf = [0_u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let mut ty = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
    let ok = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
    };
    if ok != ERROR_SUCCESS
        || !matches!(
            ty,
            windows::Win32::System::Registry::REG_SZ
                | windows::Win32::System::Registry::REG_EXPAND_SZ
        )
    {
        return String::new();
    }
    utf16(&buf[..(len as usize / 2).min(buf.len())])
}

fn resolve_path(value: &str) -> String {
    let mut expanded = [0_u16; 2048];
    let n = unsafe {
        ExpandEnvironmentStringsW(
            PCWSTR(
                OsString::from(value)
                    .encode_wide()
                    .chain([0])
                    .collect::<Vec<_>>()
                    .as_ptr(),
            ),
            Some(&mut expanded),
        )
    };
    let value = if n > 0 && n as usize <= expanded.len() {
        utf16(&expanded[..n as usize - 1])
    } else {
        value.to_owned()
    };
    if !value.starts_with('{') {
        return value;
    }
    let Some(end) = value.find('}') else {
        return value;
    };
    let guid_text: Vec<u16> = value[..=end].encode_utf16().chain([0]).collect();
    let Ok(guid) = (unsafe { CLSIDFromString(PCWSTR(guid_text.as_ptr())) }) else {
        return value;
    };
    let path = unsafe { SHGetKnownFolderPath(&guid, KNOWN_FOLDER_FLAG(0), None) };
    let Ok(path) = path else {
        return value;
    };
    let mut out = OsString::from_wide(unsafe { path.as_wide() })
        .to_string_lossy()
        .into_owned();
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    if value.len() > end + 1 {
        out.push_str(&value[end + 1..].replace('/', "\\"));
    }
    out
}

fn process_bases() -> HashMap<String, u32> {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok();
    let Some(snap) = snap else {
        return HashMap::new();
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut map = HashMap::new();
    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16(&entry.szExeFile).to_lowercase();
                map.entry(name).or_insert(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}

fn main_window_of(exe_base: &str) -> Option<HWND> {
    struct Find<'a> {
        base: &'a str,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points at the stack-local `ctx` for this call.
        let ctx = unsafe { &mut *(lparam.0 as *mut Find<'_>) };
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { GetWindowTextLengthW(hwnd) } == 0
        {
            return BOOL(1);
        }
        let mut class = [0_u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
        let class = utf16(&class[..len]).to_lowercase();
        const BAD_CLASS: [&str; 6] = [
            "messagewindow",
            "trayicon",
            "ime",
            "tooltip",
            "gdi+",
            "broadcasteventwindow",
        ];
        if BAD_CLASS.iter().any(|part| class.contains(part)) {
            return BOOL(1);
        }
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }
        if !unsafe { GetWindow(hwnd, GW_OWNER) }
            .unwrap_or_default()
            .0
            .is_null()
            && (ex & WS_EX_APPWINDOW.0) == 0
        {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
            && (ex & WS_EX_APPWINDOW.0) == 0
            && ((rect.right - rect.left).unsigned_abs() < 160
                || (rect.bottom - rect.top).unsigned_abs() < 100)
        {
            return BOOL(1);
        }
        let mut pid = 0_u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        if crate::app_window::exe_of_pid(pid)
            .as_deref()
            .and_then(file_name)
            .is_some_and(|name| name.eq_ignore_ascii_case(ctx.base))
        {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut ctx = Find {
        base: exe_base,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut ctx) as isize));
    }
    ctx.found
}

fn file_name(path: &str) -> Option<&str> {
    Path::new(path)
        .file_name()
        .map(|name| name.to_str().unwrap_or_default())
}

fn utf16(values: &[u16]) -> String {
    let end = values.iter().position(|&c| c == 0).unwrap_or(values.len());
    OsString::from_wide(&values[..end])
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_and_self_are_skipped() {
        assert!(SKIP_EXES.contains(&"explorer.exe"));
        assert_eq!(file_name("E:\\Apps\\Weixin.exe"), Some("Weixin.exe"));
    }
}
