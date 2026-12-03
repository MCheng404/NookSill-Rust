//! Actions offered by the tray panel's own context menu.

use super::TrayUiIcon;
use crate::app_window;
use std::path::Path;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    mouse_event, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendNotifyMessageW, SetCursorPos, SetForegroundWindow, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

/// Send the icon's own Shell notification messages without fallback.
#[must_use]
pub fn send_callback(icon: &TrayUiIcon) -> bool {
    click(icon, WM_LBUTTONDOWN, WM_LBUTTONUP)
}

/// Left click / Open / activate: send the icon's own Shell notification.
#[must_use]
pub fn activate(icon: &TrayUiIcon) -> bool {
    click(icon, WM_LBUTTONDOWN, WM_LBUTTONUP)
        || real_click(icon.rect, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        || wake_exe(icon.exe.as_deref())
}

/// Registry-discovered icons have no callback; focus their running window.
fn wake_exe(exe: Option<&str>) -> bool {
    let Some(exe) = exe else {
        return false;
    };
    let Some(hwnd) = app_window::find_window_of(exe) else {
        return false;
    };
    app_window::activate_window(hwnd.0 as isize)
}

/// Show the application's own tray menu through its registered callback.
#[must_use]
pub fn context_menu(icon: &TrayUiIcon) -> bool {
    // Some applications only dismiss their menu when another window becomes
    // foreground before the right-click callback.
    if icon.owner_hwnd != 0 {
        // SAFETY: a stale hwnd only makes the call fail.
        unsafe {
            let _ = SetForegroundWindow(HWND(icon.owner_hwnd as *mut core::ffi::c_void));
        }
    }
    click(icon, WM_RBUTTONDOWN, WM_RBUTTONUP)
        || real_click(icon.rect, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        || super::native_menu::open(&icon.label, icon.exe.as_deref())
}

/// UIA-discovered icons have no callback data; click their notification button.
fn real_click(
    rect: (i32, i32, i32, i32),
    down: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    up: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
) -> bool {
    if rect.2 == 0 || rect.3 == 0 {
        return false;
    }
    if unsafe { SetCursorPos(rect.0 + rect.2 / 2, rect.1 + rect.3 / 2) }.is_err() {
        return false;
    }
    unsafe {
        mouse_event(down, 0, 0, 0, 0);
        mouse_event(up, 0, 0, 0, 0);
    }
    true
}

fn click(icon: &TrayUiIcon, down: u32, up: u32) -> bool {
    if icon.owner_hwnd == 0 || icon.callback_message == 0 {
        return false;
    }
    // SAFETY: a stale hwnd only makes SendNotifyMessageW fail.
    let hwnd = HWND(icon.owner_hwnd as *mut core::ffi::c_void);
    let id = WPARAM(icon.callback_id as usize);
    let ok_down =
        unsafe { SendNotifyMessageW(hwnd, icon.callback_message, id, LPARAM(down as isize)) };
    let ok_up = unsafe { SendNotifyMessageW(hwnd, icon.callback_message, id, LPARAM(up as isize)) };
    ok_down.is_ok() && ok_up.is_ok()
}

/// Open containing folder: reveal the executable's directory in Explorer.
#[must_use]
pub fn open_folder(icon: &TrayUiIcon) -> bool {
    let Some(exe) = icon.exe.as_deref() else {
        return false;
    };
    let Some(parent) = Path::new(exe).parent() else {
        return false;
    };
    crate::launch::open_folder(&parent.to_string_lossy()).is_ok()
}

/// End process: terminate the icon's owner after a safety check.
///
/// Never terminate this process, PID 0/4, or Explorer: the dock itself lives
/// in this process and killing Explorer would take down the taskbar the panel
/// is reading.
pub fn terminate(icon: &TrayUiIcon) -> Result<(), super::TrayUiError> {
    let pid = icon.pid;
    if pid == 0 || pid == 4 || pid == std::process::id() {
        return Err(super::TrayUiError::Terminate);
    }
    if icon.exe.as_deref().is_some_and(|exe| {
        Path::new(exe)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
    }) {
        return Err(super::TrayUiError::Terminate);
    }

    // SAFETY: PROCESS_TERMINATE is the only requested right and the handle is
    // closed after use.
    let process = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
        .map_err(|_| super::TrayUiError::Terminate)?;
    let ok = unsafe { TerminateProcess(process, 1) }.is_ok();
    // SAFETY: `process` was opened above and is not used afterwards.
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(process);
    }
    if ok {
        Ok(())
    } else {
        Err(super::TrayUiError::Terminate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon() -> TrayUiIcon {
        TrayUiIcon {
            label: "App".to_owned(),
            pid: 42,
            exe: None,
            bitmap: None,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: None,
            rect: (0, 0, 0, 0),
        }
    }

    #[test]
    fn no_callback_is_a_noop() {
        assert!(!activate(&icon()));
        assert!(!context_menu(&icon()));
    }
}
