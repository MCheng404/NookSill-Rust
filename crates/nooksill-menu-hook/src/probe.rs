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

/// `LABELS` index of the two hook targets in the shared table.
const SHOW_SLOT: usize = 0;
const MEASURE_SLOT: usize = 1;

static SHOW_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static MEASURE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SINK: OnceLock<ProbeSink> = OnceLock::new();
static KEEP: OnceLock<Mutex<Vec<Detour>>> = OnceLock::new();

/// Count one message-hook entry; cheap enough for every message.
pub fn note_hook_call() {
    if let Some(sink) = SINK.get() {
        sink.record_hook_call();
        return;
    }
    if let Some(sink) = ProbeSink::open() {
        let _ = SINK.set(sink);
        if let Some(sink) = SINK.get() {
            sink.record_hook_call();
        }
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
    let (Some(show_rva), Some(measure_rva)) = (reader.rva(SHOW_SLOT), reader.rva(MEASURE_SLOT))
    else {
        sink.set_state(2);
        return;
    };
    // SAFETY: the module is already mapped in this process.
    let module = unsafe { GetModuleHandleW(w!("SystemTray.dll")) }.ok();
    let base = module.map_or(0, |handle: HMODULE| handle.0 as usize);
    sink.set_tray_module(base as u64);
    if base == 0 {
        sink.set_state(2);
        return;
    }
    let _ = SINK.set(sink);
    let keep = KEEP.get_or_init(|| Mutex::new(Vec::new()));
    let mut installed = 0_usize;
    // SAFETY: both targets are real functions and the hooks share their ABI.
    unsafe {
        if let Ok(detour) = Detour::install(
            (base + show_rva as usize) as *mut u8,
            show_hook as *const u8,
        ) {
            SHOW_ORIGINAL.store(detour.original() as usize, Ordering::Release);
            if let Ok(mut kept) = keep.lock() {
                kept.push(detour);
            }
            installed += 1;
        }
        if let Ok(detour) = Detour::install(
            (base + measure_rva as usize) as *mut u8,
            measure_hook as *const u8,
        ) {
            MEASURE_ORIGINAL.store(detour.original() as usize, Ordering::Release);
            if let Ok(mut kept) = keep.lock() {
                kept.push(detour);
            }
            installed += 1;
        }
    }
    if let Some(sink) = SINK.get() {
        sink.set_state(if installed == 2 { 1 } else { 2 });
    }
}

fn is_explorer() -> bool {
    let mut buffer = [0_u16; 260];
    // SAFETY: `buffer` is writable for 260 units.
    let len = unsafe { GetModuleFileNameW(None, &mut buffer) } as usize;
    if len == 0 {
        return false;
    }
    let path = String::from_utf16_lossy(&buffer[..len.min(buffer.len())]);
    path.rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

unsafe extern "system" fn show_hook(this: *mut c_void, point: u64, kind: i32) {
    if let Some(sink) = SINK.get() {
        sink.record_show(this as u64);
    }
    let original = SHOW_ORIGINAL.load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the trampoline holds the relocated prologue of `Show`.
        let call: unsafe extern "system" fn(*mut c_void, u64, i32) =
            unsafe { std::mem::transmute(original) };
        unsafe { call(this, point, kind) };
    }
}

unsafe extern "system" fn measure_hook(this: *mut c_void, size: *const c_void) {
    if let Some(sink) = SINK.get() {
        sink.record_measure(this as u64);
    }
    let original = MEASURE_ORIGINAL.load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the trampoline holds the relocated prologue of `Measure`.
        let call: unsafe extern "system" fn(*mut c_void, *const c_void) =
            unsafe { std::mem::transmute(original) };
        unsafe { call(this, size) };
    }
}
