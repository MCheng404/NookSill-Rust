//! Read-only detour probe inside `explorer.exe`.
//!
//! The hooks record how often the overflow flyout is shown and measured and
//! which `this` pointer it carries, then call the original function unchanged.
//! Nothing is read through the internal interfaces and no behaviour changes;
//! the point is to prove the detours survive inside explorer before any
//! interface call is attempted.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use nooksill_detour::Detour;
use nooksill_shm::{ProbeSink, SymsReader};
use windows::core::w;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Threading::{CreateThread, Sleep, THREAD_CREATION_FLAGS};

/// `LABELS` index of the two hook targets in the shared table.
const SHOW_SLOT: usize = 0;
const MEASURE_SLOT: usize = 1;
/// How long the injected thread waits for the shell to map its tray module.
const TRAY_WAIT_TRIES: u32 = 60;
const TRAY_WAIT_MS: u32 = 500;

static SHOW_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static MEASURE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SINK: OnceLock<ProbeSink> = OnceLock::new();
static KEEP: OnceLock<Mutex<Vec<Detour>>> = OnceLock::new();

/// Entered from `DllMain` when the Dock loads this DLL into the shell.
///
/// Only a thread is started here: the loader lock is held, so opening a mapping
/// or patching code must wait until `DllMain` returns.
pub fn start_from_loader() {
    if !is_explorer() {
        return;
    }
    // SAFETY: the thread body only opens the mapping and patches two functions.
    unsafe {
        let _ = CreateThread(
            None,
            0,
            Some(init_thread),
            None,
            THREAD_CREATION_FLAGS(0),
            None,
        );
    }
}

unsafe extern "system" fn init_thread(_parameter: *mut c_void) -> u32 {
    // The shell loads SystemTray.dll on its own schedule, so the probe must not
    // race it. Waiting is safe here: this thread is not on any hook path.
    for _ in 0..TRAY_WAIT_TRIES {
        // SAFETY: a plain module lookup.
        if unsafe { GetModuleHandleW(w!("SystemTray.dll")) }.is_ok() {
            break;
        }
        // SAFETY: sleeping on a dedicated thread.
        unsafe { Sleep(TRAY_WAIT_MS) };
    }
    install_if_explorer();
    0
}

/// Count one message-hook entry.
///
/// This runs inside every injected process on its message path, so it must stay
/// a cached pointer plus one atomic add: no mapping open, no allocation and no
/// file IO. Anything heavier here takes the whole desktop down with it.
pub fn note_hook_call() {
    if let Some(sink) = SINK.get() {
        sink.record_hook_call();
    }
}

/// Install the two detours when this process is explorer and the Dock
/// published the symbol table. Every failure path returns quietly.
pub fn install_if_explorer() {
    if !is_explorer() {
        return;
    }
    let Some(reader) = SymsReader::open() else {
        return;
    };
    let Some(sink) = ProbeSink::open() else {
        return;
    };
    sink.record_explorer();
    // SAFETY: the module is already mapped in this process when the shell uses it.
    let module = unsafe { GetModuleHandleW(w!("SystemTray.dll")) }.ok();
    let base = module.map_or(0, |handle: HMODULE| handle.0 as usize);
    sink.set_tray_module(base as u64);
    if base == 0 {
        sink.set_state(3);
        return;
    }
    let _ = SINK.set(sink);
    let keep = KEEP.get_or_init(|| Mutex::new(Vec::new()));
    let mut installed = 0_usize;
    // Each target is optional: the Dock publishes zero for a hook it does not
    // want patched, which is how one detour at a time gets bisected.
    // SAFETY: both targets are real functions and the hooks share their ABI.
    unsafe {
        if let Some(rva) = reader.rva(SHOW_SLOT) {
            if let Ok(detour) =
                Detour::install((base + rva as usize) as *mut u8, show_hook as *const u8)
            {
                SHOW_ORIGINAL.store(detour.original() as usize, Ordering::Release);
                if let Ok(mut kept) = keep.lock() {
                    kept.push(detour);
                }
                installed += 1;
            }
        }
        if let Some(rva) = reader.rva(MEASURE_SLOT) {
            if let Ok(detour) =
                Detour::install((base + rva as usize) as *mut u8, measure_hook as *const u8)
            {
                MEASURE_ORIGINAL.store(detour.original() as usize, Ordering::Release);
                if let Ok(mut kept) = keep.lock() {
                    kept.push(detour);
                }
                installed += 1;
            }
        }
    }
    if let Some(sink) = SINK.get() {
        sink.set_state(if installed > 0 { 1 } else { 2 });
    }
}

/// Whether this process is the shell, compared without allocating.
fn is_explorer() -> bool {
    let mut buffer = [0_u16; 260];
    // SAFETY: `buffer` is writable for 260 units.
    let len = unsafe { GetModuleFileNameW(None, &mut buffer) } as usize;
    if len == 0 {
        return false;
    }
    let path = &buffer[..len.min(buffer.len())];
    let start = path
        .iter()
        .rposition(|unit| *unit == u16::from(b'\\'))
        .map_or(0, |index| index + 1);
    let tail = &path[start..];
    const WANT: &[u8] = b"explorer.exe";
    tail.len() == WANT.len()
        && tail
            .iter()
            .zip(WANT)
            .all(|(unit, want)| (*unit as u8).to_ascii_lowercase() == *want)
}

unsafe extern "system" fn show_hook(this: *mut c_void, point: u64, kind: i32) {
    let original = SHOW_ORIGINAL.load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the trampoline holds the relocated prologue of `Show`.
        let call: unsafe extern "system" fn(*mut c_void, u64, i32) =
            unsafe { std::mem::transmute(original) };
        unsafe { call(this, point, kind) };
    }
}

unsafe extern "system" fn measure_hook(this: *mut c_void, size: *const c_void) {
    let original = MEASURE_ORIGINAL.load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the trampoline holds the relocated prologue of `Measure`.
        let call: unsafe extern "system" fn(*mut c_void, *const c_void) =
            unsafe { std::mem::transmute(original) };
        unsafe { call(this, size) };
    }
}
