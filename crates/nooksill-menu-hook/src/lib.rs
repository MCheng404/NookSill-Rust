//! Hooks for native menus inside the shell process.
//!
//! The hook is bound to the taskbar thread only. A global hook maps this DLL
//! into every GUI process, and a fault there takes unrelated applications down;
//! restricting it to explorer keeps the blast radius to the shell.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, HBRUSH, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, FindWindowW, GetClassNameW, GetClientRect, GetWindowLongPtrW,
    GetWindowThreadProcessId, SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx,
    GWLP_WNDPROC, HHOOK, HOOKPROC, MSG, WH_GETMESSAGE, WNDPROC,
};

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const PROBE_MAGIC: u32 = 0x4E4F4F4B;
const PROBE_VERSION: u32 = 1;
const CAP_MENU: u32 = 1;
const CAP_NOTIFY: u32 = 2;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_NCDESTROY: u32 = 0x0082;
// "#32768" as UTF-16; comparing wide units avoids a per-message allocation.
const MENU_CLASS_W: [u16; 6] = [0x23, 0x33, 0x32, 0x37, 0x36, 0x38];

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
mod probe;
mod tone;
mod windhawk;

static MODULE: OnceLock<isize> = OnceLock::new();
static HOOK: AtomicIsize = AtomicIsize::new(0);
static ORIGINALS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
static PIN: OnceLock<usize> = OnceLock::new();
// Most messages repeat the same non-menu window; skip the lock and the probe.
static LAST_PLAIN: AtomicIsize = AtomicIsize::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
static PROBE_TRIED: AtomicBool = AtomicBool::new(false);

/// DLL entry point. Keep it allocation-free and lock-free.
#[no_mangle]
pub extern "system" fn DllMain(instance: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        let _ = MODULE.set(instance.0 as isize);
        // The Dock may load this DLL straight into the shell; hook dispatch
        // never reaches explorer, so the probe starts from the loader instead.
        probe::start_from_loader();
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
    BOOL(i32::from(HOOK.load(Ordering::Relaxed) != 0))
}

/// Install the global message hook. `bg` is a GDI `COLORREF` (`0x00BBGGRR`).
///
/// # Safety
///
/// Must be called from the DLL's own module handle. The hook stays active
/// until [`uninstall`] is called or the installer process exits.
#[no_mangle]
pub unsafe extern "system" fn install(bg: u32, dock: isize) -> BOOL {
    // The injected copies read these from the mapping; this process is the
    // only one that ever runs `install`.
    tone::publish(bg, dock);
    if HOOK.load(Ordering::Relaxed) != 0 {
        return BOOL(1);
    }
    let Some(module) = MODULE.get().copied() else {
        return BOOL(0);
    };
    // Bind to the taskbar thread only. A global hook would map this DLL into
    // every GUI process and any fault would take unrelated applications down.
    // SAFETY: the class name is static; the thread id is owned by the shell.
    let Some(tid) = (unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) })
        .ok()
        .map(|window| unsafe { GetWindowThreadProcessId(window, None) })
        .filter(|tid| *tid != 0)
    else {
        return BOOL(0);
    };
    notify::install();
    let hook: HOOKPROC = Some(hook_proc);
    match unsafe {
        SetWindowsHookExW(
            WH_GETMESSAGE,
            hook,
            Some(HINSTANCE(module as *mut c_void)),
            tid,
        )
    } {
        Ok(handle) => {
            HOOK.store(handle.0 as isize, Ordering::Relaxed);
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
    let old = HOOK.swap(0, Ordering::Relaxed);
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
    probe::note_hook_call();
    // Windows loads this DLL into each GUI process before calling the hook.
    // Re-check imports so modules loaded later are patched too; the first
    // message must probe, later ones only every 32nd to keep the path cheap.
    if TICKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(32) {
        notify::refresh_modules();
        if !PROBE_TRIED.swap(true, Ordering::Relaxed) {
            probe::install_if_explorer();
        }
    }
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
    let key = hwnd.0 as isize;
    if LAST_PLAIN.load(Ordering::Relaxed) == key {
        return;
    }
    let mut buf = [0_u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 || buf[..len as usize] != MENU_CLASS_W {
        LAST_PLAIN.store(key, Ordering::Relaxed);
        return;
    }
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
    if msg == WM_ERASEBKGND {
        paint(hwnd, HDC(wparam.0 as *mut c_void));
        return LRESULT(1);
    }
    if msg == WM_PRINTCLIENT {
        paint(hwnd, HDC(wparam.0 as *mut c_void));
    }
    let key = hwnd.0 as isize;
    let old = ORIGINALS
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|m| m.get(&key).copied());
    if msg == WM_NCDESTROY {
        if let Some(previous) = old {
            // SAFETY: `previous` was read from this window's GWLP_WNDPROC.
            unsafe {
                let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, previous);
            }
        }
        if let Some(mut map) = ORIGINALS.get().and_then(|m| m.lock().ok()) {
            map.remove(&key);
        }
    }
    let Some(previous) = old else {
        return LRESULT(0);
    };
    // SAFETY: `previous` was read from GWLP_WNDPROC of this live window.
    unsafe {
        let proc: WNDPROC = std::mem::transmute(previous);
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    }
}

fn paint(hwnd: HWND, target: HDC) {
    let mut rect = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_err() {
        return;
    }
    let bg = tone::background();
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
