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
use windows::core::{w, IUnknown, Interface, GUID, HSTRING};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Threading::{CreateThread, Sleep, THREAD_CREATION_FLAGS};
use windows::Win32::System::WinRT::RoGetActivationFactory;

/// `LABELS` index of the two hook targets in the shared table.
const SHOW_SLOT: usize = 0;
const MEASURE_SLOT: usize = 1;
/// `IApplicationStatics`, reflected from the WinSDK metadata.
const IID_APPLICATION_STATICS: GUID = GUID::from_values(
    0x0649_9997,
    0xf7b4,
    0x45fe,
    [0xb7, 0x63, 0x75, 0x77, 0xd1, 0xd3, 0xcb, 0x4a],
);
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
    report_application();
    install_if_explorer();
    0
}

/// Read `Application::Current()` and publish the pointer.
///
/// This is the entry to the public WinRT route: the tray's view models hang off
/// the XAML visual tree, and reading them through interfaces never patches code,
/// so Control Flow Guard stays out of the way. Only the getter runs for now;
/// the tree walk comes after this reports a live application.
fn report_application() {
    let Some(sink) = ProbeSink::open() else {
        return;
    };
    // SAFETY: this thread is not on a hook path and owns its COM apartment.
    let value = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let name: HSTRING = "Windows.UI.Xaml.Application".into();
        let Ok(unknown) = RoGetActivationFactory::<IUnknown>(&name) else {
            return;
        };
        let mut statics: *mut c_void = core::ptr::null_mut();
        let queried = {
            let vtable = *unknown.as_raw().cast::<*const *const c_void>();
            let query: unsafe extern "system" fn(
                *mut c_void,
                *const GUID,
                *mut *mut c_void,
            ) -> i32 = core::mem::transmute(*vtable.add(0));
            query(unknown.as_raw(), &IID_APPLICATION_STATICS, &raw mut statics)
        };
        if queried != 0 || statics.is_null() {
            return;
        }
        let mut current: *mut c_void = core::ptr::null_mut();
        let vtable = *statics.cast::<*const *const c_void>();
        let get_current: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            core::mem::transmute(*vtable.add(6));
        if get_current(statics, &raw mut current) == 0 {
            current as u64
        } else {
            0
        }
    };
    sink.set_app_current(value);
    if value != 0 {
        // SAFETY: `value` is the object the getter just handed out.
        unsafe { dump_iids(value as *mut c_void) };
        // GetXamlType is deliberately not called here: on build 29708 it never
        // returns inside the shell and wedges the injected thread. Keeping only
        // the interface dump leaves the shell untouched while recording enough
        // to try again on another build.
    }
}

/// Write every interface the shell's `Application` object implements.
///
/// `IApplication` carries no window list, so the visual tree has to be reached
/// through whatever this build actually exposes. This is a plain `IInspectable`
/// call on the injected thread, never on a hook path.
unsafe fn dump_iids(object: *mut c_void) {
    let mut count = 0_u32;
    let mut iids: *mut GUID = core::ptr::null_mut();
    // SAFETY: slot 3 of IInspectable is GetIids; both out pointers are local.
    let vtable = *object.cast::<*const *const c_void>();
    let get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> i32 =
        core::mem::transmute(*vtable.add(3));
    if get_iids(object, &raw mut count, &raw mut iids) != 0 || iids.is_null() {
        return;
    }
    // SAFETY: the callee returned `count` IID entries at `iids`.
    let list = core::slice::from_raw_parts(iids, count as usize);
    let mut text = String::new();
    for iid in list {
        text.push_str(&format!("{iid:?}\n"));
    }
    let _ = std::fs::write(std::env::temp_dir().join("nooksill-app-iids.txt"), text);
}

/// Module base and the two hook RVAs, when the shell loaded its tray module
/// and the Dock published the table.
pub fn tray_targets() -> Option<(usize, u64, u64)> {
    let reader = SymsReader::open()?;
    let show = reader.rva(SHOW_SLOT)?;
    let measure = reader.rva(MEASURE_SLOT)?;
    // SAFETY: a plain module lookup.
    let module = unsafe { GetModuleHandleW(w!("SystemTray.dll")) }.ok()?;
    Some((module.0 as usize, show, measure))
}

/// Entry point of the `Show` detour, for the Windhawk hook engine.
pub fn show_hook_ptr() -> *const c_void {
    show_hook as *const c_void
}

/// Entry point of the `Measure` detour, for the Windhawk hook engine.
pub fn measure_hook_ptr() -> *const c_void {
    measure_hook as *const c_void
}

/// Store the trampolines the hook engine handed back.
pub fn set_originals(show: usize, measure: usize) {
    SHOW_ORIGINAL.store(show, Ordering::Release);
    MEASURE_ORIGINAL.store(measure, Ordering::Release);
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
