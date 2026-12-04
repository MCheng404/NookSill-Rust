//! DbgHelp enumeration and mangled name matching for `SystemTray.dll`.

use std::collections::BTreeMap;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::{
    SymCleanup, SymEnumSymbolsW, SymInitializeW, SymLoadModuleExW, SymSetOptions, SYMBOL_INFOW,
    SYMOPT_DEFERRED_LOADS,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::SymError;

/// Load base used while enumerating; RVAs are relative to it.
const PROBE_BASE: u64 = 0x1_0000_0000;

/// Mangled fragments per target. Mangled names start with `?`, which keeps the
/// private `catch$` / `dtor$` records out of the match.
pub const TARGETS: [(&str, &[&str]); 10] = [
    (
        "OverflowXamlIslandManager::Show",
        &["?Show@OverflowXamlIslandManager@SystemTray@winrt@@"],
    ),
    (
        "NotificationAreaOverflow::Measure",
        &[
            "?Measure@?$consume_Windows_UI_Xaml_IUIElement@UNotificationAreaOverflow@SystemTray@winrt@@",
        ],
    ),
    (
        "IID IIconConfiguration",
        &["??$guid_v@UIIconConfiguration@SystemTray@winrt@@@impl@winrt@@"],
    ),
    (
        "vftable IconConfiguration",
        &[
            "??_7?$produce@UIconConfiguration@implementation@SystemTray@winrt@@UIIconConfiguration@",
        ],
    ),
    (
        "IconConfiguration::get_DataModel",
        &[
            "?get_DataModel@?$produce@UIconConfiguration@implementation@SystemTray@winrt@@UIIconConfiguration@",
        ],
    ),
    (
        "IID INotificationAreaIconsDataModel",
        &["??$guid_v@UINotificationAreaIconsDataModel@SystemTray@winrt@@@impl@winrt@@"],
    ),
    (
        "vftable IconsDataModel",
        &[
            "??_7?$produce@UNotificationAreaIconsDataModel@implementation@SystemTray@winrt@@UINotificationAreaIconsDataModel@",
        ],
    ),
    (
        "IconsDataModel::get_UDKObject",
        &[
            "?get_UDKObject@?$produce@UNotificationAreaIconsDataModel@implementation@SystemTray@winrt@@UINotificationAreaIconsDataModel@",
        ],
    ),
    (
        "IID IIconContentViewModel",
        &["??$guid_v@UIIconContentViewModel@SystemTray@winrt@@@impl@winrt@@"],
    ),
    (
        "vftable ImageIconContentViewModel",
        &[
            "??_7?$produce@UImageIconContentViewModel@implementation@SystemTray@winrt@@UIIconContentViewModel@",
        ],
    ),
];

type Collected = Vec<(String, u64)>;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn collect(
    info: *const SYMBOL_INFOW,
    _size: u32,
    context: *const core::ffi::c_void,
) -> windows::core::BOOL {
    // SAFETY: `context` points at the vector on the caller's stack.
    let out = unsafe { &mut *context.cast_mut().cast::<Collected>() };
    // SAFETY: DbgHelp filled the struct and NameLen wide characters.
    let (name, address) = unsafe {
        let units = std::slice::from_raw_parts(
            (*info).Name.as_ptr().cast::<u16>(),
            (*info).NameLen as usize,
        );
        (String::from_utf16_lossy(units), (*info).Address)
    };
    out.push((name, address));
    windows::core::BOOL(1)
}

/// Enumerate `dll` with `pdb_dir` on the search path and match every target.
pub fn resolve(dll: &Path, pdb_dir: &Path) -> Result<BTreeMap<String, u64>, SymError> {
    let image = wide(&dll.to_string_lossy());
    let module = wide("SystemTray.dll");
    let search = wide(&pdb_dir.to_string_lossy());
    // SAFETY: a pseudo handle plus an explicit search path is the documented setup.
    let process: HANDLE = unsafe { GetCurrentProcess() };
    unsafe {
        SymSetOptions(SYMOPT_DEFERRED_LOADS);
    }
    if unsafe { SymInitializeW(process, PCWSTR(search.as_ptr()), false) }.is_err() {
        return Err(SymError::Symbols);
    }
    let base = unsafe {
        SymLoadModuleExW(
            process,
            None,
            PCWSTR(image.as_ptr()),
            PCWSTR(module.as_ptr()),
            PROBE_BASE,
            0,
            None,
            None,
        )
    };
    let mut symbols: Collected = Vec::new();
    if base != 0 {
        let context: *const core::ffi::c_void = (&raw mut symbols).cast();
        let _ =
            unsafe { SymEnumSymbolsW(process, base, PCWSTR::null(), Some(collect), Some(context)) };
    }
    unsafe {
        let _ = SymCleanup(process);
    }
    if symbols.is_empty() {
        return Err(SymError::Symbols);
    }
    let mut rvas = BTreeMap::new();
    for (label, wanted) in TARGETS {
        let found = symbols.iter().find(|(name, _)| {
            name.starts_with('?') && wanted.iter().all(|part| name.contains(part))
        });
        if let Some((_, address)) = found {
            rvas.insert(label.to_owned(), address.saturating_sub(base));
        }
    }
    Ok(rvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_labels_match_the_shared_table_order() {
        for (index, (label, _)) in TARGETS.iter().enumerate() {
            assert_eq!(*label, nooksill_core::tray_syms::LABELS[index]);
        }
    }

    #[test]
    fn every_target_has_at_least_one_fragment() {
        assert!(TARGETS.iter().all(|(_, parts)| !parts.is_empty()));
    }

    #[test]
    fn the_fragment_table_has_no_duplicate_labels() {
        let mut labels = TARGETS.iter().map(|(label, _)| *label).collect::<Vec<_>>();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), TARGETS.len());
    }

    #[test]
    fn a_private_record_never_matches_a_target() {
        let private = "`winrt::SystemTray::OverflowXamlIslandManager::Show'::`1'::dtor$3";
        let wanted = TARGETS[0].1;
        assert!(!private.starts_with('?'));
        assert!(!wanted.iter().all(|part| private.contains(part)));
    }
}
