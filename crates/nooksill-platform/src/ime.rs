//! Input-method widget actions: layouts, on-screen keyboard and emoji panel.
//!
//! The widget only draws and hit-tests; every system call lives here.

use windows::core::HSTRING;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, GetKeyboardLayout, GetKeyboardLayoutList, HKL, KEYEVENTF_KEYUP, VK_LWIN,
    VK_OEM_PERIOD,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, SW_SHOWNORMAL,
    WM_INPUTLANGCHANGEREQUEST,
};

/// One installed keyboard layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// `HKL` as an opaque handle value.
    pub hkl: usize,
    /// Display name, e.g. "US" or "Microsoft Pinyin".
    pub name: String,
}

/// Installed keyboard layouts, in system order.
#[must_use]
pub fn layouts() -> Vec<Layout> {
    let mut raw = [HKL::default(); 16];
    // SAFETY: the buffer is sized; the call writes at most that many handles.
    let n = unsafe { GetKeyboardLayoutList(Some(&mut raw)) }.max(0) as usize;
    raw[..n.min(raw.len())]
        .iter()
        .map(|&h| Layout {
            hkl: h.0 as usize,
            name: layout_name(h.0 as usize),
        })
        .collect()
}

/// `HKL` of the foreground window's thread.
#[must_use]
pub fn current() -> Option<usize> {
    // SAFETY: read-only query; a null foreground returns a null thread id.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return None;
        }
        let tid = GetWindowThreadProcessId(fg, None);
        let hkl = GetKeyboardLayout(tid);
        (!hkl.is_invalid()).then_some(hkl.0 as usize)
    }
}

/// Switches the foreground window to `hkl`.
pub fn switch_to(hkl: usize) {
    // SAFETY: posting a layout-change request to another window is allowed;
    // the shell or the app applies it.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_invalid() {
            let _ = PostMessageW(
                Some(fg),
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(hkl as isize),
            );
        }
    }
}

/// Shows the Windows touch keyboard.
///
/// `TabTip.exe` is the real touch keyboard; `osk.exe` is the desktop fallback
/// for systems where the ink service is not installed (Windows 10 LTSC, some
/// Server SKUs).
pub fn show_keyboard() {
    let tabtip = format!(
        "{}\\microsoft shared\\ink\\TabTip.exe",
        std::env::var("CommonProgramFiles")
            .unwrap_or_else(|_| r"C:\Program Files\Common Files".into())
    );
    let target = if std::path::Path::new(&tabtip).is_file() {
        tabtip
    } else {
        "osk.exe".to_owned()
    };
    open(&target);
}

/// Opens the emoji and symbol panel with Win+`.`.
pub fn show_emoji() {
    // SAFETY: synthetic keystrokes are the documented way to open this panel.
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_OEM_PERIOD.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_OEM_PERIOD.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn open(target: &str) {
    let verb = HSTRING::from("open");
    let file = HSTRING::from(target);
    // SAFETY: plain shell open; the return value is a pseudo handle above 32.
    unsafe {
        let _ = ShellExecuteW(None, &verb, &file, None, None, SW_SHOWNORMAL);
    }
}

/// Human name of a layout: registry `Layout Text`, else the locale name.
fn layout_name(hkl: usize) -> String {
    let mut out = [0u16; 96];
    for pass in 0..2 {
        let id = if pass == 0 {
            hkl as u32
        } else {
            (hkl as u32) & 0xffff
        };
        let path = HSTRING::from(format!(
            r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{id:08X}"
        ));
        let mut key = HKEY::default();
        // SAFETY: key and buffer are local; the buffer length is in bytes.
        unsafe {
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &path, Some(0), KEY_READ, &mut key).is_err() {
                continue;
            }
            let mut bytes = (out.len() * 2) as u32;
            let ok = RegGetValueW(
                key,
                None,
                windows::core::w!("Layout Text"),
                RRF_RT_REG_SZ,
                None,
                Some(out.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            );
            let _ = RegCloseKey(key);
            if ok.is_ok() {
                return utf16z(&out);
            }
        }
    }
    // Locale display name is a reasonable last resort (e.g. "English (US)").
    use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SLOCALIZEDDISPLAYNAME};
    let lcid = (hkl as u32) & 0xffff;
    // SAFETY: buffer is local and sized in UTF-16 units.
    unsafe {
        let n = GetLocaleInfoW(lcid, LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut out));
        if n > 0 {
            return utf16z(&out);
        }
    }
    format!("{:04X}", (hkl as u32) & 0xffff)
}

fn utf16z(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
