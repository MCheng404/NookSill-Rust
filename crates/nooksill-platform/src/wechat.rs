//! WeChat-specific helpers used by the tray panel menu.

use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};

/// Trigger WeChat's default screenshot hotkey (Alt+A).
#[must_use]
pub fn screenshot() -> bool {
    let alt = VK_MENU.0 as u8;
    let a = b'A';
    unsafe {
        keybd_event(alt, 0, Default::default(), 0);
        keybd_event(a, 0, Default::default(), 0);
        keybd_event(a, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(alt, 0, KEYEVENTF_KEYUP, 0);
    }
    true
}
