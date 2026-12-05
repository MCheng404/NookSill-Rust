//! Verify the WinRT interfaces and vtable slots the tray reader will call.
//!
//! Usage: cargo run -p nooksill-platform --example winrt_probe
//!
//! Everything runs in this process, so a wrong IID or slot shows up as a failed
//! HRESULT here instead of as a crashed shell.

use windows::core::{IUnknown, Interface, GUID, HSTRING};
use windows::Win32::System::WinRT::RoGetActivationFactory;

const IID_APPLICATION_STATICS: GUID = GUID::from_values(
    0x0649_9997,
    0xf7b4,
    0x45fe,
    [0xb7, 0x63, 0x75, 0x77, 0xd1, 0xd3, 0xcb, 0x4a],
);
const IID_VISUAL_TREE_HELPER_STATICS: GUID = GUID::from_values(
    0xe757_58c4,
    0xd25d,
    0x4b1d,
    [0x97, 0x1f, 0x59, 0x6f, 0x17, 0xf1, 0x2b, 0xaa],
);
const IID_XAML_METADATA_PROVIDER: GUID = GUID::from_values(
    0xb376_5d69,
    0x68a5,
    0x4b32,
    [0x88, 0x61, 0xfd, 0xb9, 0x0c, 0x1f, 0x58, 0x36],
);

type Raw = *mut core::ffi::c_void;

/// Slot 0 of IUnknown.
type QueryInterface = unsafe extern "system" fn(Raw, *const GUID, *mut Raw) -> i32;
/// `IApplicationStatics::get_Current`, slot 6 after the IInspectable prefix.
type GetCurrent = unsafe extern "system" fn(Raw, *mut Raw) -> i32;
/// `IVisualTreeHelperStatics::GetChildrenCount`, slot 11.
type GetChildrenCount = unsafe extern "system" fn(Raw, Raw, *mut i32) -> i32;
/// `IXamlMetadataProvider::GetXamlType`, slot 6.
type GetXamlType = unsafe extern "system" fn(Raw, *const u16, *mut Raw) -> i32;

/// Activate a WinRT class and query one interface off it.
fn activate(class: &str, iid: &GUID) -> Result<Raw, i32> {
    let name: HSTRING = class.into();
    // SAFETY: the class name is well formed and the factory is process wide.
    let unknown: IUnknown = unsafe { RoGetActivationFactory(&name) }.map_err(|e| e.code().0)?;
    let mut out: Raw = core::ptr::null_mut();
    // SAFETY: slot 0 of IUnknown is QueryInterface.
    let hr = unsafe {
        let vtable = *unknown.as_raw().cast::<*const *const core::ffi::c_void>();
        let query: QueryInterface = core::mem::transmute(*vtable.add(0));
        query(unknown.as_raw(), iid, &raw mut out)
    };
    if hr == 0 && !out.is_null() {
        Ok(out)
    } else {
        Err(hr)
    }
}

/// Read one vtable slot as a function pointer of the requested shape.
unsafe fn slot<T>(object: Raw, index: usize) -> T {
    // SAFETY: the caller picks a slot that exists on `object`, and `T` is a
    // function pointer type of the same size as the stored pointer.
    unsafe {
        let vtable = *object.cast::<*const *const core::ffi::c_void>();
        core::mem::transmute_copy(&*vtable.add(index))
    }
}

fn main() {
    nooksill_platform::win::ensure_com();
    println!("=== activation factories ===");
    for (class, iid) in [
        ("Windows.UI.Xaml.Application", &IID_APPLICATION_STATICS),
        (
            "Windows.UI.Xaml.Media.VisualTreeHelper",
            &IID_VISUAL_TREE_HELPER_STATICS,
        ),
    ] {
        match activate(class, iid) {
            Ok(_) => println!("ok    {class}"),
            Err(code) => println!("fail  {class} hr={code:#010x}"),
        }
    }

    println!("=== slot probes ===");
    match activate("Windows.UI.Xaml.Application", &IID_APPLICATION_STATICS) {
        Ok(statics) => {
            let mut current: Raw = core::ptr::null_mut();
            // SAFETY: slot 6 comes from the reflected interface layout.
            let hr = unsafe {
                let call: GetCurrent = slot(statics, 6);
                call(statics, &raw mut current)
            };
            println!("get_Current [6] hr={hr:#010x} current={current:?} (null: no XAML app here)");
        }
        Err(code) => println!("skip  Application statics hr={code:#010x}"),
    }

    match activate(
        "Windows.UI.Xaml.Media.VisualTreeHelper",
        &IID_VISUAL_TREE_HELPER_STATICS,
    ) {
        Ok(statics) => {
            let mut count = 0_i32;
            // SAFETY: a null object is rejected by the callee, and slot 11 is
            // the reflected GetChildrenCount.
            let hr = unsafe {
                let call: GetChildrenCount = slot(statics, 11);
                call(statics, core::ptr::null_mut(), &raw mut count)
            };
            println!("GetChildrenCount [11] hr={hr:#010x} count={count}");
        }
        Err(code) => println!("skip  VisualTreeHelper statics hr={code:#010x}"),
    }

    println!("=== XAML metadata provider ===");
    match activate("Windows.UI.Xaml.Application", &IID_XAML_METADATA_PROVIDER) {
        Ok(provider) => {
            let text: HSTRING = "SystemTray.IconViewModel".into();
            let mut xaml_type: Raw = core::ptr::null_mut();
            // SAFETY: slot 6 of the reflected provider interface; the HSTRING
            // outlives the call.
            let hr = unsafe {
                let call: GetXamlType = slot(provider, 6);
                call(provider, text.as_ptr(), &raw mut xaml_type)
            };
            println!("GetXamlType [6] hr={hr:#010x} type={xaml_type:?} (null outside the shell)");
        }
        Err(code) => println!("skip  metadata provider hr={code:#010x}"),
    }
}
