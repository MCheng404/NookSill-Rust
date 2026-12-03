//! Global hooks for native menus and notification icon registrations.
//!
//! The DLL is installed by the Dock process. Windows maps it into every GUI
//! process; each process then subclasses its own `#32768` menu windows, which
//! is the only supported way to paint a native menu owned by another process.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, HBRUSH, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, GetClassNameW, GetClientRect, GetWindowLongPtrW,
    SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx, GWLP_WNDPROC, HHOOK, HOOKPROC, MSG,
    WH_GETMESSAGE, WNDPROC,
};

const MENU_CLASS: &str = "#32768";
const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const PROBE_MAGIC: u32 = 0x4E4F4F4B;
const PROBE_VERSION: u32 = 1;
const CAP_MENU: u32 = 1;
const CAP_NOTIFY: u32 = 2;

/// ABI shared with the Dock loader; fields are appended only with a version bump.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HookProbe {
    pub magic: u32,
    pub version: u32,
    pub caps: u32,
    pub reserved: u32,
}

mod notify;

static MODULE: OnceLock<isize> = OnceLock::new();
static HOOK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static BG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x0021262B);
static ORIGINALS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
static PIN: OnceLock<usize> = OnceLock::new();

/// DLL entry point. Keep it allocation-free and lock-free.
#[no_mangle]
pub extern "system" fn DllMain(instance: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        let _ = MODULE.set(instance.0 as isize);
    } else if reason == DLL_PROCESS_DETACH {
        restore_all();
    }
    BOOL(1)
}

/// Static capability report used by the Dock before injection.
#[no_mangle]
pub extern "system" fn probe() -> HookProbe {
    HookProbe {
        magic: PROBE_MAGIC,
        version: PROBE_VERSION,
        caps: CAP_MENU | CAP_NOTIFY,
        reserved: 0,
    }
}

/// Whether the calling process already installed the global hook.
#[no_mangle]
pub extern "system" fn status() -> BOOL {
    BOOL(i32::from(
        HOOK.load(std::sync::atomic::Ordering::Relaxed) != 0,
    ))
}

/// Install the global message hook. `bg` is a GDI `COLORREF` (`0x00BBGGRR`).
///
/// # Safety
///
/// Must be called from the DLL's own module handle. The hook stays active
/// until [`uninstall`] is called or the installer process exits.
#[no_mangle]
pub unsafe extern "system" fn install(bg: u32, dock: isize) -> BOOL {
    BG.store(bg, std::sync::atomic::Ordering::Relaxed);
    notify::set_dock(dock);
    if HOOK.load(std::sync::atomic::Ordering::Relaxed) != 0 {
        return BOOL(1);
    }
    let Some(module) = MODULE.get().copied() else {
        return BOOL(0);
    };
    // The global hook also acts as the injection carrier for the notify hook.
    notify::install();
    let hook: HOOKPROC = Some(hook_proc);
    match unsafe {
        SetWindowsHookExW(
            WH_GETMESSAGE,
            hook,
            Some(HINSTANCE(module as *mut c_void)),
            0,
        )
    } {
        Ok(handle) => {
            HOOK.store(handle.0 as isize, std::sync::atomic::Ordering::Relaxed);
            // Apps that registered icons before injection only re-register on
            // this documented broadcast; without it the panel starts empty.
            notify::nudge_registrations();
            BOOL(1)
        }
        Err(_) => BOOL(0),
    }
}

/// Remove the global hook.
///
/// # Safety
///
/// Call once from the installer process while no hook callback is active.
#[no_mangle]
pub unsafe extern "system" fn uninstall() -> BOOL {
    let old = HOOK.swap(0, std::sync::atomic::Ordering::Relaxed);
    if old == 0 {
        return BOOL(1);
    }
    BOOL(i32::from(
        unsafe { UnhookWindowsHookEx(HHOOK(old as *mut c_void)) }.is_ok(),
    ))
}

/// Keep this DLL mapped after the Dock exits and Windows removes the hook.
fn pin_self() {
    let _ = PIN.get_or_init(|| {
        let Some(module) = MODULE.get().copied() else {
            return 0;
        };
        let mut path = [0_u16; 260];
        // SAFETY: `module` is this DLL and `path` is writable for 260 units.
        let len =
            unsafe { GetModuleFileNameW(Some(HMODULE(module as *mut c_void)), &mut path) } as usize;
        if len == 0 || len >= path.len() {
            return 0;
        }
        // SAFETY: `path` is NUL terminated by GetModuleFileNameW.
        unsafe { LoadLibraryW(PCWSTR(path.as_ptr())).map_or(0, |h| h.0 as usize) }
    });
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Each injected process takes its own reference before any patch is made.
    pin_self();
    // Windows loads this DLL into each GUI process before calling the hook.
    // Re-check imports so modules loaded later are patched too.
    notify::refresh_modules();
    if code >= 0 && lparam.0 != 0 {
        // SAFETY: GetMessage hooks receive a writable MSG pointer.
        let msg = &*(lparam.0 as *const MSG);
        if !msg.hwnd.0.is_null() {
            subclass_if_menu(msg.hwnd);
        }
    }
    // SAFETY: hook chain parameters are passed through unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn subclass_if_menu(hwnd: HWND) {
    let mut buf = [0_u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len == 0 {
        return;
    }
    let class = String::from_utf16_lossy(&buf[..len as usize]);
    if class != MENU_CLASS {
        return;
    }
    let key = hwnd.0 as isize;
    let originals = ORIGINALS.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut map) = originals.lock() else {
        return;
    };
    if map.contains_key(&key) {
        return;
    }
    // SAFETY: the handle is live and the index is the documented window proc.
    let old = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    if old == 0 {
        return;
    }
    let new = (menu_proc as *const c_void) as isize;
    // SAFETY: `menu_proc` has the WNDPROC signature and `old` is restored on
    // WM_NCDESTROY or process detach.
    if unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, new) } != 0 {
        map.insert(key, old);
    }
}

unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == 0x0014 {
        paint(hwnd, HDC(wparam.0 as *mut c_void));
        return LRESULT(1);
    }
    if msg == 0x0318 {
        paint(hwnd, HDC(wparam.0 as *mut c_void));
    }
    let key = hwnd.0 as isize;
    let old = ORIGINALS
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|m| m.get(&key).copied())
        .unwrap_or(0);
    if msg == 0x0082 {
        if let Some(mut map) = ORIGINALS.get().and_then(|m| m.lock().ok()) {
            map.remove(&key);
        }
    }
    if old == 0 {
        return LRESULT(0);
    }
    // SAFETY: `old` was read from GWLP_WNDPROC of this live window.
    unsafe {
        let proc: WNDPROC = std::mem::transmute(old);
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    }
}

fn paint(hwnd: HWND, target: HDC) {
    let mut rect = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_err() {
        return;
    }
    let bg = BG.load(std::sync::atomic::Ordering::Relaxed);
    // SAFETY: the brush is created, used for one fill, then deleted.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(bg));
        if !brush.0.is_null() {
            let _ = FillRect(target, &rect, HBRUSH(brush.0));
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }
}

fn restore_all() {
    let Some(originals) = ORIGINALS.get() else {
        return;
    };
    let Ok(map) = originals.lock() else {
        return;
    };
    for (hwnd, old) in map.iter() {
        // SAFETY: the window may already be gone; SetWindowLongPtrW then fails
        // harmlessly. The pointer came from this window's GWLP_WNDPROC.
        unsafe {
            let _ = SetWindowLongPtrW(HWND(*hwnd as *mut c_void), GWLP_WNDPROC, *old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_self_runs_once() {
        pin_self();
        let first = PIN.get().copied();
        assert!(first.is_some());
        pin_self();
        assert_eq!(PIN.get().copied(), first);
    }
}
