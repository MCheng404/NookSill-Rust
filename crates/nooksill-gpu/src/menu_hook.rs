//! Loader for the global native-menu subclass DLL.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use nooksill_core::hook_trust;
use windows::core::{s, BOOL};
use windows::Win32::Foundation::{FreeLibrary, HWND};
use windows::Win32::System::LibraryLoader::GetProcAddress;

mod probe;

pub use probe::ProbeReport;

/// Mirrors `nooksill_menu_hook::HookProbe`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HookInfo {
    pub magic: u32,
    pub version: u32,
    pub caps: u32,
    pub reserved: u32,
}

type InstallFn = unsafe extern "system" fn(u32, isize) -> BOOL;

// The injected copies read both values from the mapping, so republishing only
// needs the export address and the last colour that was pushed.
static INSTALL_FN: AtomicUsize = AtomicUsize::new(0);
static LAST_BG: AtomicU32 = AtomicU32::new(u32::MAX);

/// Install the hook with a GDI `COLORREF`. The module is intentionally kept
/// loaded here and in every injected process; unlinked IAT thunks and menu
/// window procs must outlive the Dock process.
///
/// Returns false when the DLL is missing or the export cannot be resolved.
#[must_use]
pub fn install(bg: i32, hwnd: HWND) -> bool {
    let Some(path) = dll_path() else {
        return false;
    };
    let report = probe::interrogate(&path);
    if !report.ok {
        eprintln!(
            "[menu-hook] probe rejected {}: {}",
            report.path.display(),
            report.reason
        );
        return false;
    }
    if !trusted(&path, &report.sha256) {
        return false;
    }
    let Ok((module, _)) = probe::load_checked(&path) else {
        return false;
    };
    // SAFETY: `probe` verified the DLL exports the matching ABI.
    let Some(addr) = (unsafe { GetProcAddress(module, s!("install")) }) else {
        unsafe {
            let _ = FreeLibrary(module);
        }
        return false;
    };
    let install: InstallFn = unsafe { std::mem::transmute(addr) };
    let ok = unsafe { install(bg as u32, hwnd.0 as isize) }.as_bool();
    if !ok {
        unsafe {
            let _ = FreeLibrary(module);
        }
        return false;
    }
    INSTALL_FN.store(addr as usize, Ordering::Release);
    LAST_BG.store(bg as u32, Ordering::Release);
    let _ = module;
    true
}

/// Push a new menu background to every injected copy without re-probing the
/// DLL. Cheap enough to call before each native menu opens.
pub fn sync_background(bg: i32, hwnd: HWND) {
    let raw = bg as u32;
    if LAST_BG.load(Ordering::Relaxed) == raw {
        return;
    }
    let addr = INSTALL_FN.load(Ordering::Acquire);
    if addr == 0 {
        return;
    }
    // SAFETY: the address is the `install` export resolved by `install` above.
    let install: InstallFn = unsafe { std::mem::transmute(addr) };
    if unsafe { install(raw, hwnd.0 as isize) }.as_bool() {
        LAST_BG.store(raw, Ordering::Release);
    }
}

/// Trust the digest on first use and refuse a different DLL afterwards.
fn trusted(path: &Path, sha256: &[u8; 32]) -> bool {
    let hex = hook_trust::to_hex(sha256);
    match hook_trust::read() {
        Some(known) if known != hex => {
            eprintln!(
                "[menu-hook] digest mismatch for {}; delete {} to re-trust",
                path.display(),
                hook_trust::trust_path().display()
            );
            false
        }
        Some(_) => true,
        None => hook_trust::write(&hex).is_ok(),
    }
}

/// Inspect the selected hook DLL without installing the global hook.
#[must_use]
pub fn probe() -> ProbeReport {
    dll_path().map_or_else(
        || ProbeReport {
            path: PathBuf::new(),
            ok: false,
            reason: "missing",
            machine: 0,
            installed: false,
            sha256: [0; 32],
            info: None,
        },
        |path| probe::interrogate(&path),
    )
}

pub(crate) fn dll_path() -> Option<PathBuf> {
    let dir = std::env::var_os("NOOKSILL_HOOK_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()?
                .parent()
                .map(Path::to_path_buf)
        })?;
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !is_hook_name(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if newest.as_ref().is_none_or(|(stamp, _)| modified > *stamp) {
            newest = Some((modified, entry.path()));
        }
    }
    newest.map(|(_, path)| path)
}

/// Only the packaged slots for this build may be injected into every GUI
/// process; a newer file with any other name beside the exe is ignored.
fn is_hook_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let Some(rest) = lower.strip_prefix("nooksill-menu-hook-") else {
        return false;
    };
    let Some(stem) = rest.strip_suffix(".dll") else {
        return false;
    };
    let stem = stem.strip_suffix(".next").unwrap_or(stem);
    let version = nooksill_core::VERSION;
    if stem == version {
        return true;
    }
    // `update::stage` appends `-<n>` when the versioned name is still locked.
    stem.rsplit_once('-')
        .is_some_and(|(base, suffix)| base == version && suffix.parse::<u32>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_builds_slots_are_injectable() {
        let version = nooksill_core::VERSION;
        assert!(is_hook_name(&format!("nooksill-menu-hook-{version}.dll")));
        assert!(is_hook_name(&format!(
            "nooksill-menu-hook-{version}.next.dll"
        )));
        assert!(is_hook_name(&format!("nooksill-menu-hook-{version}-2.dll")));
        assert!(!is_hook_name("nooksill-menu-hook.dll"));
        assert!(!is_hook_name("nooksill-menu-hook-9.9.9.dll"));
        assert!(!is_hook_name("nooksill-menu-hook-payload.dll"));
        assert!(!is_hook_name("payload.dll"));
    }
}
