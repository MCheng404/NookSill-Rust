//! PDB identity and acquisition for the tray symbol resolver.

use std::fs;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
    WINHTTP_OPTION_SECURE_PROTOCOLS,
};

use crate::SymError;

const SYMBOL_SERVER: &str = "msdl.microsoft.com";
const DEBUG_TYPE_CODEVIEW: u32 = 2;

/// Identity a PDB is published under.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdbId {
    pub guid: String,
    pub age: u32,
}

impl PdbId {
    /// The folder name the symbol server uses for this build.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}{:x}", self.guid, self.age)
    }
}

/// Read the CodeView record from a PE image.
pub fn pdb_id(dll: &Path) -> Result<PdbId, SymError> {
    let bytes = fs::read(dll).map_err(|_| SymError::Image)?;
    let pe = le_u32(&bytes, 0x3C).ok_or(SymError::Image)? as usize;
    let section_count = le_u16(&bytes, pe + 6).ok_or(SymError::Image)? as usize;
    let optional_size = le_u16(&bytes, pe + 20).ok_or(SymError::Image)? as usize;
    let optional = pe + 24;
    let magic = le_u16(&bytes, optional).ok_or(SymError::Image)?;
    let directories = optional + if magic == 0x20B { 112 } else { 96 };
    let debug_rva = le_u32(&bytes, directories + 6 * 8).ok_or(SymError::Image)? as usize;
    let debug_size = le_u32(&bytes, directories + 6 * 8 + 4).ok_or(SymError::Image)? as usize;
    let table = pe + 24 + optional_size;
    let sections = (0..section_count)
        .filter_map(|index| {
            let at = table + index * 40;
            Some((
                le_u32(&bytes, at + 12)? as usize,
                le_u32(&bytes, at + 8)? as usize,
                le_u32(&bytes, at + 20)? as usize,
                le_u32(&bytes, at + 16)? as usize,
            ))
        })
        .collect::<Vec<_>>();
    let to_offset = |rva: usize| {
        sections
            .iter()
            .find(|(va, virtual_size, _, raw_size)| {
                rva >= *va && rva < *va + (*virtual_size).max(*raw_size)
            })
            .map(|(va, _, raw, _)| raw + (rva - va))
    };
    let base = to_offset(debug_rva).ok_or(SymError::Image)?;
    for index in 0..debug_size / 28 {
        let entry = base + index * 28;
        if le_u32(&bytes, entry + 12) != Some(DEBUG_TYPE_CODEVIEW) {
            continue;
        }
        let record = le_u32(&bytes, entry + 24).ok_or(SymError::Image)? as usize;
        if bytes.get(record..record + 4) != Some(b"RSDS") {
            continue;
        }
        let raw = bytes.get(record + 4..record + 20).ok_or(SymError::Image)?;
        // The symbol server uses the GUID in struct form: Data1/Data2/Data3 are
        // little endian, the trailing eight bytes are copied as they are.
        let guid = format!(
            "{:08X}{:04X}{:04X}{}",
            u32::from_le_bytes(raw[0..4].try_into().map_err(|_| SymError::Image)?),
            u16::from_le_bytes(raw[4..6].try_into().map_err(|_| SymError::Image)?),
            u16::from_le_bytes(raw[6..8].try_into().map_err(|_| SymError::Image)?),
            raw[8..16]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>()
        );
        let age = le_u32(&bytes, record + 20).ok_or(SymError::Image)?;
        return Ok(PdbId { guid, age });
    }
    Err(SymError::Image)
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Folder that holds the PDB and the resolved RVA cache for one build.
#[must_use]
pub fn cache_dir(root: &Path, id: &PdbId) -> PathBuf {
    root.join(id.key())
}

/// Download the PDB into `dir` unless it is already there.
pub fn ensure_pdb(id: &PdbId, dir: &Path, module: &str) -> Result<PathBuf, SymError> {
    fs::create_dir_all(dir).map_err(|_| SymError::Io)?;
    let pdb = module.replace(".dll", ".pdb");
    let target = dir.join(&pdb);
    if target.metadata().is_ok_and(|meta| meta.len() > 0) {
        return Ok(target);
    }
    let path = format!(
        "/download/symbols/SystemTray.pdb/{}/SystemTray.pdb",
        id.key()
    );
    let bytes = download(&path)?;
    fs::write(&target, bytes).map_err(|_| SymError::Io)?;
    Ok(target)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn download(path: &str) -> Result<Vec<u8>, SymError> {
    let agent = wide("NookSill/1.0");
    let host = wide(SYMBOL_SERVER);
    let verb = wide("GET");
    let object = wide(path);
    // SAFETY: every handle is checked and closed on each path below.
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err(SymError::Network);
        }
        // WinHTTP negotiates TLS 1.0 by default and the symbol server refuses it.
        let protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_ne_bytes();
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            Some(&protocols),
        );
        let connection = WinHttpConnect(session, PCWSTR(host.as_ptr()), 443, 0);
        if connection.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err(SymError::Network);
        }
        let request = WinHttpOpenRequest(
            connection,
            PCWSTR(verb.as_ptr()),
            PCWSTR(object.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connection);
            let _ = WinHttpCloseHandle(session);
            return Err(SymError::Network);
        }
        let mut out = Vec::new();
        let mut ok = WinHttpSendRequest(request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(request, std::ptr::null_mut()).is_ok();
        while ok {
            let mut available = 0_u32;
            if WinHttpQueryDataAvailable(request, &raw mut available).is_err() || available == 0 {
                break;
            }
            let mut chunk = vec![0_u8; available as usize];
            let mut read = 0_u32;
            if WinHttpReadData(request, chunk.as_mut_ptr().cast(), available, &raw mut read)
                .is_err()
            {
                ok = false;
                break;
            }
            chunk.truncate(read as usize);
            out.extend_from_slice(&chunk);
        }
        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connection);
        let _ = WinHttpCloseHandle(session);
        if !ok || out.is_empty() {
            return Err(SymError::Network);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_matches_the_symbol_server_layout() {
        let id = PdbId {
            guid: "29673E4E115F47A98F516AC7FB96661C".to_owned(),
            age: 1,
        };
        assert_eq!(id.key(), "29673E4E115F47A98F516AC7FB96661C1");
    }

    #[test]
    fn a_non_image_has_no_pdb_id() {
        let dir = std::env::temp_dir().join("nooksill-syms-non-image");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("not-a-dll.bin");
        std::fs::write(&path, [0_u8; 512]).unwrap();
        assert_eq!(pdb_id(&path), Err(SymError::Image));
        let _ = std::fs::remove_file(&path);
    }
}
