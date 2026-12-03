//! Pre-injection checks for the global menu hook DLL.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use windows::core::{s, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use super::HookInfo;

const PROBE_MAGIC: u32 = 0x4E4F4F4B;
const PROBE_VERSION: u32 = 1;
const REQUIRED_CAPS: u32 = 3;
const MAX_DLL_BYTES: u64 = 64 * 1024 * 1024;

/// Result of loading and interrogating the hook DLL.
#[derive(Clone, Debug)]
pub struct ProbeReport {
    pub path: PathBuf,
    pub ok: bool,
    pub reason: &'static str,
    pub machine: u16,
    pub installed: bool,
    pub sha256: [u8; 32],
    pub info: Option<HookInfo>,
}

impl ProbeReport {
    fn fail(path: &Path, reason: &'static str) -> Self {
        Self {
            path: path.to_path_buf(),
            ok: false,
            reason,
            machine: 0,
            installed: false,
            sha256: [0; 32],
            info: None,
        }
    }
}

/// Call the exported probe and status functions without installing hooks.
pub fn interrogate(path: &Path) -> ProbeReport {
    let (machine, sha256) = match inspect_file(path) {
        Ok(found) => found,
        Err(reason) => return ProbeReport::fail(path, reason),
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated; PE and architecture were checked.
    let Ok(module) = (unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }) else {
        return ProbeReport::fail(path, "load");
    };
    // SAFETY: `probe` is exported by the matching DLL built in this repo.
    let Some(address) = (unsafe { GetProcAddress(module, s!("probe")) }) else {
        unsafe {
            let _ = FreeLibrary(module);
        }
        return ProbeReport::fail(path, "export");
    };
    let probe: unsafe extern "system" fn() -> HookInfo = unsafe { core::mem::transmute(address) };
    let info = unsafe { probe() };
    let installed = unsafe {
        GetProcAddress(module, s!("status"))
            .map(|addr| {
                let status: unsafe extern "system" fn() -> windows::core::BOOL =
                    core::mem::transmute(addr);
                status().as_bool()
            })
            .unwrap_or(false)
    };
    let reason = if info.magic != PROBE_MAGIC {
        "magic"
    } else if info.version != PROBE_VERSION {
        "version"
    } else if info.caps & REQUIRED_CAPS != REQUIRED_CAPS {
        "caps"
    } else {
        ""
    };
    if !reason.is_empty() {
        unsafe {
            let _ = FreeLibrary(module);
        }
        return ProbeReport::fail(path, reason);
    }
    ProbeReport {
        path: path.to_path_buf(),
        ok: true,
        reason: "",
        machine,
        installed,
        sha256,
        info: Some(info),
    }
}

/// Return the loaded module only after all safety checks pass.
pub fn load_checked(path: &Path) -> Result<(HMODULE, HookInfo), ProbeReport> {
    let report = interrogate(path);
    if !report.ok {
        return Err(report);
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the same path was already probed successfully in this process.
    match unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
        Ok(module) => Ok((module, report.info.unwrap_or_default())),
        Err(_) => Err(ProbeReport::fail(path, "load")),
    }
}

fn inspect_file(path: &Path) -> Result<(u16, [u8; 32]), &'static str> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .ok_or("name")?;
    if !name.starts_with("nooksill-menu-hook") || !name.ends_with(".dll") {
        return Err("name");
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| "missing")?;
    if meta.file_type().is_symlink() {
        return Err("link");
    }
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_DLL_BYTES {
        return Err("size");
    }
    let bytes = std::fs::read(path).map_err(|_| "read")?;
    let machine = parse_pe(&bytes)?;
    let digest = Sha256::digest(&bytes);
    Ok((machine, digest.into()))
}

fn parse_pe(bytes: &[u8]) -> Result<u16, &'static str> {
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return Err("dos");
    }
    let pe = le_u32(bytes, 0x3C).ok_or("dos")? as usize;
    if &bytes.get(pe..pe + 4).ok_or("pe")? != b"PE\0\0" {
        return Err("pe");
    }
    let machine = le_u16(bytes, pe + 4).ok_or("pe")?;
    if machine != 0x8664 {
        return Err("arch");
    }
    if le_u16(bytes, pe + 22).ok_or("pe")? & 0x2000 == 0 {
        return Err("dll");
    }
    if le_u16(bytes, pe + 24).ok_or("pe")? != 0x20B {
        return Err("pe32plus");
    }
    let sections = le_u16(bytes, pe + 6).ok_or("pe")? as usize;
    let optional = le_u16(bytes, pe + 20).ok_or("pe")? as usize;
    let table = pe
        .checked_add(24)
        .and_then(|at| at.checked_add(optional))
        .ok_or("sections")?;
    for i in 0..sections {
        let at = table
            .checked_add(i.checked_mul(40).ok_or("sections")?)
            .ok_or("sections")?;
        let chars = le_u32(bytes, at + 36).ok_or("sections")?;
        if chars & 0xA000_0000 == 0xA000_0000 {
            return Err("wx_section");
        }
    }
    Ok(machine)
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pe_bytes(section_chars: u32) -> Vec<u8> {
        let mut bytes = vec![0_u8; 0x148 + 40];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C..0x40].copy_from_slice(&0x40_u32.to_le_bytes());
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x44..0x46].copy_from_slice(&0x8664_u16.to_le_bytes());
        bytes[0x46..0x48].copy_from_slice(&1_u16.to_le_bytes());
        bytes[0x54..0x56].copy_from_slice(&0x00F0_u16.to_le_bytes());
        bytes[0x56..0x58].copy_from_slice(&0x2000_u16.to_le_bytes());
        bytes[0x58..0x5A].copy_from_slice(&0x020B_u16.to_le_bytes());
        bytes[0x148 + 36..0x148 + 40].copy_from_slice(&section_chars.to_le_bytes());
        bytes
    }

    #[test]
    fn parse_pe_accepts_plain_dll() {
        assert_eq!(parse_pe(&pe_bytes(0x6000_0020)), Ok(0x8664));
    }

    #[test]
    fn parse_pe_rejects_writable_executable_section() {
        assert_eq!(parse_pe(&pe_bytes(0xE000_0020)), Err("wx_section"));
    }
}
