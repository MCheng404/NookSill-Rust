//! Cross-process hook parameters.
//!
//! `install` runs in the Dock process only, so per-process statics cannot
//! carry the menu background or the Dock window into the injected copies.
//! The Dock publishes both in a named page-file mapping; every injected copy
//! opens it once and reads the fields from then on.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ,
    PAGE_READWRITE,
};

const TONE_NAME: &str = r"Local\NookSillMenuHook";
const TONE_MAGIC: u32 = 0x4E4F_4F4B;
const TONE_BYTES: usize = 16;
const DEFAULT_BG: u32 = 0x0021_262B;

#[repr(C)]
struct Tone {
    magic: u32,
    bg: u32,
    dock: u64,
}

static VIEW: AtomicUsize = AtomicUsize::new(0);
static MISSING: AtomicBool = AtomicBool::new(false);

fn wide_name() -> Vec<u16> {
    TONE_NAME.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Create the mapping and write both fields. Called once by the Dock.
pub fn publish(bg: u32, dock: isize) {
    let name = wide_name();
    // SAFETY: page-file mapping of a fixed size with a NUL terminated name.
    let Ok(mapping) = (unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            TONE_BYTES as u32,
            PCWSTR(name.as_ptr()),
        )
    }) else {
        return;
    };
    // SAFETY: the mapping is TONE_BYTES long and this process owns the write side.
    let mapped = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, TONE_BYTES) };
    // The view keeps the section alive; the handle is not needed afterwards.
    unsafe {
        let _ = CloseHandle(mapping);
    }
    let view = mapped;
    if view.Value.is_null() {
        return;
    }
    // SAFETY: the view covers TONE_BYTES and stays mapped for the process lifetime.
    unsafe {
        view.Value.cast::<Tone>().write(Tone {
            magic: TONE_MAGIC,
            bg,
            dock: dock as u64,
        });
    }
    VIEW.store(view.Value as usize, Ordering::Release);
}

fn view() -> Option<*const Tone> {
    let cached = VIEW.load(Ordering::Acquire);
    if cached != 0 {
        return Some(cached as *const Tone);
    }
    if MISSING.load(Ordering::Relaxed) {
        return None;
    }
    let name = wide_name();
    // SAFETY: the name is NUL terminated and the section is opened read only.
    let Ok(mapping) = (unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())) })
    else {
        MISSING.store(true, Ordering::Relaxed);
        return None;
    };
    // SAFETY: the section is at least TONE_BYTES long.
    let mapped = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, TONE_BYTES) };
    unsafe {
        let _ = CloseHandle(mapping);
    }
    let view = mapped;
    if view.Value.is_null() {
        MISSING.store(true, Ordering::Relaxed);
        return None;
    }
    VIEW.store(view.Value as usize, Ordering::Release);
    Some(view.Value as *const Tone)
}

fn tone() -> Option<&'static Tone> {
    // SAFETY: the view is a live read-only mapping that is never unmapped.
    let tone = unsafe { &*view()? };
    (tone.magic == TONE_MAGIC).then_some(tone)
}

/// Menu background as a GDI `COLORREF`; the compiled-in default until published.
pub fn background() -> u32 {
    tone().map_or(DEFAULT_BG, |tone| tone.bg)
}

/// Dock window that receives tray change notifications, or zero when absent.
pub fn dock_window() -> isize {
    tone().map_or(0, |tone| tone.dock as isize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_values_are_read_back() {
        publish(0x00F4_F6F8, 0x1234);
        assert_eq!(background(), 0x00F4_F6F8);
        assert_eq!(dock_window(), 0x1234);
    }

    #[test]
    fn name_is_nul_terminated() {
        let name = wide_name();
        assert_eq!(*name.last().unwrap(), 0);
        assert_eq!(name.len(), TONE_NAME.len() + 1);
    }
}
