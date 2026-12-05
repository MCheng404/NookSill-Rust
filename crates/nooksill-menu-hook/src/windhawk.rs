//! Windhawk mod exports for the tray detour.
//!
//! Windhawk's engine handles control flow guard, which our own inline detour
//! does not. A mod is a DLL with three exports: `InternalWhModPtr`, which the
//! engine fills with its `LoadedMod*`, plus `Wh_ModInit` and `Wh_ModUninit`
//! under their C++ mangled names. The hook calls go through the engine API
//! with that mod pointer.

use std::ffi::c_void;

use windows::core::BOOL;

/// Filled by Windhawk before `Wh_ModInit` runs.
#[no_mangle]
pub static mut InternalWhModPtr: *mut c_void = std::ptr::null_mut();

/// `BOOL InternalWh_SetFunctionHook(void* mod, void* target, void* hook, void** original)`
/// from `windhawk.dll`, resolved lazily so the DLL works without Windhawk too.
type SetFunctionHook =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, *mut *mut c_void) -> BOOL;

unsafe fn engine_hook(
    target: *mut c_void,
    hook: *const c_void,
    original: *mut *mut c_void,
) -> BOOL {
    // SAFETY: `windhawk.dll` is mapped whenever the engine loads this mod.
    unsafe {
        let module = match windows::Win32::System::LibraryLoader::GetModuleHandleW(
            windows::core::w!("windhawk.dll"),
        ) {
            Ok(module) => module,
            Err(_) => return BOOL(0),
        };
        let address = windows::Win32::System::LibraryLoader::GetProcAddress(
            module,
            windows::core::s!("InternalWh_SetFunctionHook"),
        );
        let Some(address) = address else {
            return BOOL(0);
        };
        let call: SetFunctionHook = std::mem::transmute(address);
        call(InternalWhModPtr, target, hook, original)
    }
}

/// `Wh_ModInit()` - hook the two SystemTray entry points through Windhawk.
///
/// Exported with the Itanium C++ ABI name the engine looks up.
#[export_name = "_Z10Wh_ModInitv"]
pub unsafe extern "C" fn wh_mod_init() -> BOOL {
    unsafe {
        if InternalWhModPtr.is_null() {
            return BOOL(0);
        }
        let Some((base, show, measure)) = crate::probe::tray_targets() else {
            return BOOL(0);
        };
        let mut show_original: *mut c_void = std::ptr::null_mut();
        let mut measure_original: *mut c_void = std::ptr::null_mut();
        let ok_show = engine_hook(
            (base + show as usize) as *mut c_void,
            crate::probe::show_hook_ptr(),
            &raw mut show_original,
        );
        let ok_measure = engine_hook(
            (base + measure as usize) as *mut c_void,
            crate::probe::measure_hook_ptr(),
            &raw mut measure_original,
        );
        if !ok_show.as_bool() || !ok_measure.as_bool() {
            return BOOL(0);
        }
        crate::probe::set_originals(show_original as usize, measure_original as usize);
        BOOL(1)
    }
}

/// `Wh_ModUninit()` - the engine restores hooked functions itself.
#[export_name = "_Z12Wh_ModUninitv"]
pub unsafe extern "C" fn wh_mod_uninit() {
    // Nothing to do: Windhawk reverses every hook on unload.
}
