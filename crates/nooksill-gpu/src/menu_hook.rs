//! Loader for the global native-menu subclass DLL.

use std::path::{Path, PathBuf};

use windows::core::{s, BOOL};
use windows::Win32::Foundation::FreeLibrary;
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

/// Install the hook with a GDI `COLORREF`. The module is intentionally kept
/// loaded here and in every injected process; unlinked IAT thunks and menu
/// window procs must outlive the Dock process.
///
/// Returns false when the DLL is missing or the export cannot be resolved.
#[must_use]
pub fn install(bg: i32, hwnd: windows::Win32::Foundation::HWND) -> bool {
    let Some(path) = dll_path() else {
        return false;
    };
    let (module, _) = match probe::load_checked(&path) {
        Ok(found) => found,
        Err(report) => {
            eprintln!(
                "[menu-hook] probe rejected {}: {}",
                report.path.display(),
                report.reason
            );
            return false;
        }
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
    }
    let _ = module;
    ok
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

fn dll_path() -> Option<PathBuf> {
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
        if !name.starts_with("nooksill-menu-hook") || !name.ends_with(".dll") {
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
