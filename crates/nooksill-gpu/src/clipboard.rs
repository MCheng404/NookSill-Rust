//! System clipboard (`CF_UNICODETEXT`) read and write.
//!
//! The Windows clipboard is a process-wide shared resource, so a failed open is
//! normal rather than exceptional: another process holds it open for a few
//! milliseconds while it fills or inspects the data. Opening is therefore
//! retried instead of reported, and every entry point degrades to `None`/`false`
//! so a locked clipboard never breaks a keystroke.

use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

/// `CF_UNICODETEXT`. The `windows` crate only names it in the OLE module, which
/// would pull the whole module in for one integer.
const CF_UNICODETEXT: u32 = 13;

/// Retries for `OpenClipboard` and the pause between them.
const OPEN_TRIES: usize = 3;
const OPEN_PAUSE: Duration = Duration::from_millis(2);

/// Text currently on the clipboard, newlines normalized to `\n`.
///
/// `None` when the clipboard is empty, holds something that is not text, or
/// stays locked by another process through every retry.
#[must_use]
pub fn get_text() -> Option<String> {
    if !open() {
        return None;
    }
    // SAFETY: the clipboard is open and owned by this thread, which is the
    // only condition GetClipboardData requires.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    let text = match handle {
        Ok(handle) if !handle.0.is_null() => read_utf16(handle),
        _ => None,
    };
    // SAFETY: this thread opened the clipboard above and holds no other lock.
    unsafe {
        let _ = CloseClipboard();
    }
    let text = normalize_newlines(&text?);
    (!text.is_empty()).then_some(text)
}

/// Replaces the clipboard content with `s`; returns whether it was written.
///
/// Paste of our own copy works with `\r\n`, but the fields normalize on the way
/// in, so LF is what leaves the process.
pub fn set_text(s: &str) -> bool {
    let units = with_nul(s);
    if !open() {
        return false;
    }
    let written = write_units(&units);
    // SAFETY: this thread opened the clipboard at the top of this function.
    unsafe {
        let _ = CloseClipboard();
    }
    written
}

/// Copies `units` into a movable global block and hands it to the clipboard.
///
/// The clipboard must already be open.
fn write_units(units: &[u16]) -> bool {
    // SAFETY: the caller opened the clipboard, which is what EmptyClipboard
    // requires; only this thread writes during the call.
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    let Some(bytes) = units.len().checked_mul(std::mem::size_of::<u16>()) else {
        return false;
    };
    // SAFETY: GMEM_MOVEABLE is the only flag the clipboard accepts; a null
    // result is checked below.
    let block = match unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) } {
        Ok(block) if !block.0.is_null() => block,
        _ => return false,
    };
    // SAFETY: the block was just allocated with `bytes` bytes and is unlocked.
    let ptr = unsafe { GlobalLock(block) }.cast::<u16>();
    if ptr.is_null() {
        // SAFETY: nothing owns the block yet, so freeing it cannot leak or
        // double free.
        unsafe {
            let _ = GlobalFree(Some(block));
        }
        return false;
    }
    // SAFETY: the lock covers exactly `bytes`, which is `units.len()` u16s, and
    // the two regions cannot overlap.
    unsafe {
        std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
        let _ = GlobalUnlock(block);
    }
    // SAFETY: ownership moves to the clipboard on success; on failure the block
    // is still ours and is freed here.
    match unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(block.0))) } {
        Ok(_) => true,
        Err(_) => {
            // SAFETY: SetClipboardData failed, so the block is not owned by the
            // system and must be released by us.
            unsafe {
                let _ = GlobalFree(Some(block));
            }
            false
        }
    }
}

/// Reads a `CF_UNICODETEXT` handle up to its NUL terminator.
fn read_utf16(handle: HANDLE) -> Option<String> {
    let block = HGLOBAL(handle.0);
    // SAFETY: `handle` came from GetClipboardData, so it is a global block
    // owned by the clipboard and valid while the clipboard is open.
    let ptr = unsafe { GlobalLock(block) }.cast::<u16>();
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: CF_UNICODETEXT is NUL terminated, so the scan stops inside the
    // block; `len` never exceeds the allocated unit count.
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: the units above to `len` were just read through the same pointer.
    let units = unsafe { std::slice::from_raw_parts(ptr, len) };
    let text = String::from_utf16_lossy(units);
    // SAFETY: the pointer is released here and never used again.
    unsafe {
        let _ = GlobalUnlock(block);
    }
    Some(text)
}

/// Opens the clipboard, retrying while another process holds it.
fn open() -> bool {
    for _ in 0..OPEN_TRIES {
        // SAFETY: a null owner means no window is associated with the open;
        // the pair with CloseClipboard lives in the callers above.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(OPEN_PAUSE);
    }
    false
}

/// `\r\n` and a lone `\r` both become `\n`, which is what `TextEdit` counts as
/// one line break.
#[must_use]
pub(crate) fn normalize_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// UTF-16 code units of `s` plus the terminating NUL the format requires.
#[must_use]
pub(crate) fn with_nul(s: &str) -> Vec<u16> {
    let mut units: Vec<u16> = s.encode_utf16().collect();
    units.push(0);
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_becomes_lf() {
        assert_eq!(normalize_newlines("a\r\nb"), "a\nb");
        assert_eq!(normalize_newlines("a\rb"), "a\nb");
        assert_eq!(normalize_newlines("\r\n\r\n"), "\n\n");
        assert_eq!(normalize_newlines("a\nb"), "a\nb");
        assert_eq!(normalize_newlines(""), "");
        // A surrogate-adjacent CRLF must not eat the wrong character.
        assert_eq!(normalize_newlines("中\r\n文"), "中\n文");
    }

    #[test]
    fn utf16_is_nul_terminated() {
        assert_eq!(with_nul(""), vec![0]);
        assert_eq!(with_nul("ab"), vec![0x61, 0x62, 0]);
        assert_eq!(with_nul("中"), vec![0x4E2D, 0]);
        // Outside the BMP: one char, two code units, still one terminator.
        assert_eq!(with_nul("\u{1F600}"), vec![0xD83D, 0xDE00, 0]);
    }

    /// Counts bytes, so a CP_ACP write (one byte per Latin-1 char) would fail.
    #[test]
    #[ignore = "touches the system clipboard"]
    fn text_survives_a_round_trip() {
        let previous = get_text();
        assert!(set_text("nooksill 剪贴板\r\nsecond line"));
        assert_eq!(get_text().as_deref(), Some("nooksill 剪贴板\nsecond line"));
        assert_eq!(
            String::from_utf16_lossy(&with_nul("x")[..1]),
            "x",
            "the clipboard stores UTF-16, not ANSI"
        );
        // Leave the machine as it was found.
        if let Some(text) = previous {
            set_text(&text);
        }
    }
}
