//! Open an application's own tray menu through the real taskbar button.
//!
//! The upstream MiniDock v2.8.5 uses UIA name matching followed by a real
//! right click. This module follows that chain without expanding the overflow
//! area: UIA first, then the documented `Shell_NotifyIconGetRect` API.

use std::path::Path;

use windows::core::{w, BOOL, PCSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Variant::VARIANT as WinVariant;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_BoundingRectanglePropertyId,
    UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_NamePropertyId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    mouse_event, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
};
use windows::Win32::UI::Shell::NOTIFYICONIDENTIFIER;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateCursor, EnumChildWindows, EnumWindows, FindWindowW, GetClassNameW, GetCursorPos,
    SetCursorPos, SetSystemCursor, SystemParametersInfoW, OCR_APPSTARTING, OCR_HAND, OCR_IBEAM,
    OCR_NORMAL, SPI_SETCURSORS,
};

type GetTrayRect = unsafe extern "system" fn(*const NOTIFYICONIDENTIFIER, *mut RECT) -> i32;

/// Show the application's own menu for a notification icon.
pub fn open(label: &str, exe: Option<&str>) -> bool {
    let mut names = Vec::new();
    let first = label.lines().next().unwrap_or_default().trim();
    if !first.is_empty() {
        names.push(first.to_owned());
    }
    if let Some(stem) = exe.map(Path::new).and_then(|path| path.file_stem()) {
        let stem = stem.to_string_lossy().into_owned();
        if !names.iter().any(|name| name.eq_ignore_ascii_case(&stem)) {
            names.push(stem);
        }
    }
    if names.is_empty() {
        return false;
    }
    if click_named_button(&names) {
        return true;
    }
    exe.and_then(find_icon_rect).is_some_and(|rect| {
        click_rect(rect);
        true
    })
}

fn click_named_button(names: &[String]) -> bool {
    crate::win::ensure_com();
    let uia: IUIAutomation = match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) } {
        Ok(uia) => uia,
        Err(_) => return false,
    };
    let Ok(taskbar) = (unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }) else {
        return false;
    };
    let Ok(root) = (unsafe { uia.ElementFromHandle(taskbar) }) else {
        return false;
    };
    let kind = WinVariant::from(UIA_ButtonControlTypeId.0);
    let Ok(condition) = (unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind) })
    else {
        return false;
    };
    let Ok(buttons) = (unsafe { root.FindAll(TreeScope_Descendants, &condition) }) else {
        return false;
    };
    for i in 0..unsafe { buttons.Length() }.unwrap_or(0) {
        let Ok(el) = (unsafe { buttons.GetElement(i) }) else {
            continue;
        };
        let name = unsafe { el.GetCurrentPropertyValue(UIA_NamePropertyId) }
            .map(|value| value.to_string())
            .unwrap_or_default();
        if !names
            .iter()
            .any(|candidate| name.to_lowercase().contains(&candidate.to_lowercase()))
        {
            continue;
        }
        let rect = parse_rect(
            &unsafe { el.GetCurrentPropertyValue(UIA_BoundingRectanglePropertyId) }
                .map(|value| value.to_string())
                .unwrap_or_default(),
        );
        let rect = RECT {
            left: rect.0,
            top: rect.1,
            right: rect.0 + rect.2,
            bottom: rect.1 + rect.3,
        };
        if rect.right - rect.left >= 8 && rect.bottom - rect.top >= 8 {
            click_rect(rect);
            return true;
        }
    }
    false
}

fn find_icon_rect(exe: &str) -> Option<RECT> {
    let module = unsafe { GetModuleHandleW(w!("shell32.dll")) }.ok()?;
    let address =
        unsafe { GetProcAddress(module, PCSTR(c"Shell_NotifyIconGetRect".as_ptr().cast())) }?;
    let get_rect: GetTrayRect = unsafe { core::mem::transmute(address) };
    let base = Path::new(exe).file_stem()?.to_string_lossy().to_lowercase();
    let mut owners = Owners {
        base: &base,
        list: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(visit_owner), LPARAM((&raw mut owners) as isize));
        let found = owners.list.clone();
        for hwnd in found {
            let _ = EnumChildWindows(
                Some(hwnd),
                Some(visit_owner),
                LPARAM((&raw mut owners) as isize),
            );
        }
    }
    for hwnd in owners.list {
        for id in 0..64_u32 {
            let info = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: id,
                ..Default::default()
            };
            let mut rect = RECT::default();
            if unsafe { get_rect(&info, &mut rect) } == 0
                && rect.right - rect.left >= 8
                && rect.bottom - rect.top >= 8
                && rect.left > -20000
                && rect.top > -20000
            {
                return Some(rect);
            }
        }
    }
    None
}

struct Owners<'a> {
    base: &'a str,
    list: Vec<HWND>,
}

unsafe extern "system" fn visit_owner(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` points at the stack-local `owners` for this call.
    let owners = unsafe { &mut *(lparam.0 as *mut Owners<'_>) };
    let mut class = [0_u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..len]).to_lowercase();
    if class.contains("messagewindow") || class.contains("tooltip") || class.contains("ime") {
        return windows::core::BOOL(1);
    }
    let matches = crate::app_window::exe_of_window(hwnd)
        .as_deref()
        .map(Path::new)
        .and_then(|path| path.file_stem())
        .is_some_and(|stem| stem.to_string_lossy().eq_ignore_ascii_case(owners.base));
    if matches && !owners.list.contains(&hwnd) {
        owners.list.push(hwnd);
    }
    windows::core::BOOL(1)
}

fn click_rect(rect: RECT) {
    let mut point = POINT::default();
    let had_point = unsafe { GetCursorPos(&mut point) }.is_ok();
    hide_cursors();
    let x = (rect.left + rect.right) / 2;
    let y = (rect.top + rect.bottom) / 2;
    if unsafe { SetCursorPos(x, y) }.is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(30));
        unsafe {
            mouse_event(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, 0);
            std::thread::sleep(std::time::Duration::from_millis(25));
            mouse_event(MOUSEEVENTF_RIGHTUP, 0, 0, 0, 0);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    show_cursors();
    let _ = had_point;
}

fn hide_cursors() {
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let instance = HINSTANCE(module.0);
    let and_mask = [0xFF_u8; 128];
    let xor_mask = [0_u8; 128];
    for id in [OCR_NORMAL, OCR_IBEAM, OCR_HAND, OCR_APPSTARTING] {
        if let Ok(cursor) = unsafe {
            CreateCursor(
                Some(instance),
                0,
                0,
                32,
                32,
                and_mask.as_ptr().cast(),
                xor_mask.as_ptr().cast(),
            )
        } {
            unsafe {
                let _ = SetSystemCursor(cursor, id);
            }
        }
    }
}

fn show_cursors() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default());
    }
}

fn parse_rect(value: &str) -> (i32, i32, i32, i32) {
    let mut parts = value
        .split([',', ';'])
        .filter_map(|part| part.trim().parse::<i32>().ok());
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(x), Some(y), Some(w), Some(h)) => (x, y, w, h),
        _ => (0, 0, 0, 0),
    }
}
