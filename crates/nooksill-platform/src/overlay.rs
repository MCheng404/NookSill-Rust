//! Keeps the Dock below a desktop-partition panel or another app's popup menu.
//!
//! Upstream v2.9.0 reads `[Misc] RaiseAbove` (default `MyDesktop`); while such
//! a program's panel is foreground the Dock sits directly below it, and goes
//! back to topmost the moment it leaves. Explorer's `#32768` menus are handled
//! the same way, otherwise a topmost Dock covers every right-click menu.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
    IsWindowVisible, PostMessageW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MENUPOPUPSTART, GA_ROOT,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
};

/// Posted to the Dock when the foreground or a popup menu changes.
pub const WM_APP_OVERLAY: u32 = WM_APP + 5;

/// `EVENT_SYSTEM_MENUPOPUPEND`; missing from the windows crate bindings.
const EVENT_SYSTEM_MENUPOPUPEND: u32 = 7;

/// Installed hooks; dropping them unregisters both.
#[derive(Debug)]
pub struct OverlayWatch {
    fg: HWINEVENTHOOK,
    menu: HWINEVENTHOOK,
}

impl Drop for OverlayWatch {
    fn drop(&mut self) {
        // SAFETY: handles come from `SetWinEventHook` and are unhooked once.
        unsafe {
            if !self.fg.is_invalid() {
                let _ = UnhookWinEvent(self.fg);
            }
            if !self.menu.is_invalid() {
                let _ = UnhookWinEvent(self.menu);
            }
        }
    }
}

/// Installs the foreground and menu-popup hooks for `hwnd`.
#[must_use]
pub fn install(hwnd: HWND) -> OverlayWatch {
    unsafe extern "system" fn cb(
        _hook: HWINEVENTHOOK,
        _event: u32,
        _wnd: HWND,
        _id: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        // Posting only: the hook runs on a system thread and must not touch
        // window state.
        if let Some(target) = TARGET_HWND.get() {
            // SAFETY: plain message post; a destroyed window drops it.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(*target as *mut core::ffi::c_void)),
                    WM_APP_OVERLAY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
    let _ = TARGET_HWND.set(hwnd.0 as isize);
    // SAFETY: the callback is `extern "system"` and outlives the hooks; both
    // are unhooked in `Drop`.
    unsafe {
        let fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(cb),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let menu = SetWinEventHook(
            EVENT_SYSTEM_MENUPOPUPSTART,
            EVENT_SYSTEM_MENUPOPUPEND,
            None,
            Some(cb),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        OverlayWatch { fg, menu }
    }
}

/// One Dock process only; the hook callback has no context pointer.
static TARGET_HWND: std::sync::OnceLock<isize> = std::sync::OnceLock::new();

/// Window the Dock must sit below right now, if any.
///
/// A popup menu wins over the configured program list: it is transient and
/// must never be covered.
#[must_use]
pub fn target(raise_above: &str) -> Option<HWND> {
    if let Some(menu) = foreign_menu() {
        return Some(menu);
    }
    let tokens: Vec<&str> = raise_above
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    // SAFETY: read-only queries; `GetAncestor` on the foreground handle.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || TARGET_HWND.get().is_some_and(|h| fg.0 as isize == *h) {
            return None;
        }
        let root = GetAncestor(fg, GA_ROOT);
        let root = if root.is_invalid() { fg } else { root };
        if !IsWindowVisible(root).as_bool() {
            return None;
        }
        let exe = crate::app_window::exe_of_window(root)?;
        let base = exe.rsplit(['\\', '/']).next().unwrap_or(&exe);
        tokens
            .iter()
            .any(|t| base.to_lowercase().contains(&t.to_lowercase()))
            .then_some(root)
    }
}

/// Visible `#32768` popup menu owned by another process.
fn foreign_menu() -> Option<HWND> {
    let own = std::process::id();
    let mut cur = HWND::default();
    // SAFETY: enumerating with a null parent; handles are only queried.
    unsafe {
        loop {
            let Ok(next) = FindWindowExW(None, Some(cur), windows::core::w!("#32768"), None) else {
                break;
            };
            if next.is_invalid() {
                break;
            }
            cur = next;
            let mut pid = 0u32;
            GetWindowThreadProcessId(cur, Some(&raw mut pid));
            if pid != own && IsWindowVisible(cur).as_bool() {
                return Some(cur);
            }
        }
    }
    None
}

/// Class name of a window, for diagnostics.
#[must_use]
pub fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: local buffer, read-only query.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
