//! Read notification icons from Explorer's notification toolbars.
//!
//! Windows 10 and early Windows 11 builds do not expose
//! `NotifyIconSettings`; their hidden icons live in the two Explorer
//! `ToolbarWindow32` controls. This is a read-only fallback.

use std::ffi::c_void;
use std::path::Path;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows::Win32::UI::Controls::{
    TBBUTTON, TBSTATE_HIDDEN, TB_BUTTONCOUNT, TB_GETBUTTON, TB_GETBUTTONTEXTW, TB_GETITEMRECT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, IsWindow, SendMessageW,
};

use super::{TrayUiError, TrayUiIcon};

const REMOTE_BYTES: usize = 4096;

#[repr(C)]
struct TrayData {
    hwnd: isize,
    uid: u32,
    cb: u32,
    reserved: [u32; 2],
    hicon: isize,
}

/// Icons from both the visible and overflow notification toolbars.
pub fn discover() -> Result<Vec<TrayUiIcon>, TrayUiError> {
    let taskbar =
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.map_err(|_| TrayUiError::Unavailable)?;
    let notify = unsafe { FindWindowExW(Some(taskbar), None, w!("TrayNotifyWnd"), None) }
        .map_err(|_| TrayUiError::Unavailable)?;
    let pager = unsafe { FindWindowExW(Some(notify), None, w!("SysPager"), None) }.ok();
    let mut icons = Vec::new();
    if let Some(pager) = pager {
        if let Ok(toolbar) =
            unsafe { FindWindowExW(Some(pager), None, w!("ToolbarWindow32"), None) }
        {
            read_toolbar(toolbar, &mut icons);
        }
    }
    if let Ok(overflow) = unsafe { FindWindowW(w!("NotifyIconOverflowWindow"), None) } {
        if let Ok(toolbar) =
            unsafe { FindWindowExW(Some(overflow), None, w!("ToolbarWindow32"), None) }
        {
            read_toolbar(toolbar, &mut icons);
        }
    }
    if icons.is_empty() {
        Err(TrayUiError::Empty)
    } else {
        Ok(icons)
    }
}

fn read_toolbar(toolbar: HWND, icons: &mut Vec<TrayUiIcon>) {
    let mut pid = 0_u32;
    unsafe { GetWindowThreadProcessId(toolbar, Some(&raw mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    let Ok(process) = (unsafe {
        OpenProcess(
            PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION,
            false,
            pid,
        )
    }) else {
        return;
    };
    let remote = unsafe { VirtualAllocEx(process, None, REMOTE_BYTES, MEM_COMMIT, PAGE_READWRITE) };
    if remote.is_null() {
        unsafe {
            let _ = CloseHandle(process);
        }
        return;
    }
    let count =
        unsafe { SendMessageW(toolbar, TB_BUTTONCOUNT, Some(WPARAM(0)), Some(LPARAM(0))) }.0 as i32;
    for index in 0..count {
        let mut button = TBBUTTON::default();
        if unsafe {
            SendMessageW(
                toolbar,
                TB_GETBUTTON,
                Some(WPARAM(index as usize)),
                Some(LPARAM(remote as isize)),
            )
        }
        .0 == 0
            || !read(process, remote, &mut button)
            || (button.fsState as u32 & TBSTATE_HIDDEN) != 0
            || button.dwData == 0
        {
            continue;
        }
        let mut data = TrayData {
            hwnd: 0,
            uid: 0,
            cb: 0,
            reserved: [0; 2],
            hicon: 0,
        };
        if !read(process, button.dwData as *const c_void, &mut data) || data.hwnd == 0 {
            continue;
        }
        let owner = HWND(data.hwnd as *mut c_void);
        if !unsafe { IsWindow(Some(owner)) }.as_bool() {
            continue;
        }
        let Some(exe) = crate::app_window::exe_of_window(owner) else {
            continue;
        };
        let tip = button_text(toolbar, process, remote, button.idCommand);
        let label = if tip.is_empty() {
            Path::new(&exe)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            tip
        };
        if super::is_system_icon(&label, Some(&exe)) {
            continue;
        }
        let mut owner_pid = 0_u32;
        unsafe { GetWindowThreadProcessId(owner, Some(&raw mut owner_pid)) };
        let icon = TrayUiIcon {
            label,
            pid: owner_pid,
            exe: Some(exe.clone()),
            bitmap: crate::icon::shell_icon(&exe).map(|bitmap| crate::icon::scale_to(bitmap, 32)),
            owner_hwnd: data.hwnd as u64,
            callback_id: data.uid,
            callback_message: data.cb,
            aumid: crate::taskbar_apps::app_id_of_window(owner),
            rect: item_rect(toolbar, process, remote, index).unwrap_or((0, 0, 0, 0)),
        };
        if !icons.iter().any(|known| same_entry(known, &icon)) {
            icons.push(icon);
        }
    }
    unsafe {
        let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        let _ = CloseHandle(process);
    }
}

fn button_text(toolbar: HWND, process: HANDLE, remote: *mut c_void, id: i32) -> String {
    let len = unsafe {
        SendMessageW(
            toolbar,
            TB_GETBUTTONTEXTW,
            Some(WPARAM(id as usize)),
            Some(LPARAM(remote as isize)),
        )
    }
    .0;
    if len <= 0 || len as usize > 256 {
        return String::new();
    }
    let mut buf = [0_u16; 256];
    let bytes = (len as usize + 1) * 2;
    if unsafe {
        ReadProcessMemory(
            process,
            remote,
            buf.as_mut_ptr().cast(),
            bytes.min(std::mem::size_of_val(&buf)),
            None,
        )
    }
    .is_err()
    {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_owned()
}

fn item_rect(
    toolbar: HWND,
    process: HANDLE,
    remote: *mut c_void,
    index: i32,
) -> Option<(i32, i32, i32, i32)> {
    let mut rect = RECT::default();
    if unsafe {
        SendMessageW(
            toolbar,
            TB_GETITEMRECT,
            Some(WPARAM(index as usize)),
            Some(LPARAM(remote as isize)),
        )
    }
    .0 == 0
        || !read(process, remote, &mut rect)
    {
        return None;
    }
    let mut top_left = POINT {
        x: rect.left,
        y: rect.top,
    };
    let mut bottom_right = POINT {
        x: rect.right,
        y: rect.bottom,
    };
    unsafe {
        let _ = ClientToScreen(toolbar, &mut top_left);
        let _ = ClientToScreen(toolbar, &mut bottom_right);
    }
    Some((
        top_left.x,
        top_left.y,
        bottom_right.x - top_left.x,
        bottom_right.y - top_left.y,
    ))
}

fn read<T>(process: HANDLE, address: *const c_void, value: &mut T) -> bool {
    unsafe {
        ReadProcessMemory(
            process,
            address,
            (value as *mut T).cast(),
            std::mem::size_of::<T>(),
            None,
        )
    }
    .is_ok()
}

fn same_entry(a: &TrayUiIcon, b: &TrayUiIcon) -> bool {
    a.owner_hwnd == b.owner_hwnd && a.callback_id == b.callback_id
}
