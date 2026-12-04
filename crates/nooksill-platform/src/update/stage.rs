//! Staging and verification: only a hash-matched file reaches the final exe.
//!
//! The marker records the expected digest and size so a file left on disk by a
//! previous run cannot be swapped in after being tampered with.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use super::{cache, UpdateError};

const STAGED: &str = "NookSill.update.exe";
const ARCHIVE: &str = "NookSill.update.zip";
const STAGED_HOOK: &str = "NookSill.update.hook.dll";
const MARKER: &str = "NookSill.update.marker";
const MAX_EXE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_HOOK_BYTES: u64 = 64 * 1024 * 1024;

/// Where a staged update lives: next to the running exe, so the final `move`
/// stays on one volume (and therefore is atomic-ish).
#[must_use]
pub fn staging_path() -> PathBuf {
    cache::sibling(STAGED)
}

#[must_use]
pub fn archive_path() -> PathBuf {
    cache::sibling(ARCHIVE)
}

fn staged_hook_path() -> PathBuf {
    cache::sibling(STAGED_HOOK)
}

fn marker_path() -> PathBuf {
    cache::sibling(MARKER)
}

/// A unique partial file per release: a re-cut asset with the same name cannot
/// be resumed onto the bytes of the previous build.
#[must_use]
pub fn part_path(digest: &str, tag: &str) -> PathBuf {
    let short: String = digest.chars().take(8).collect();
    let safe: String = tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    cache::sibling(&format!("NookSill-{safe}-{short}.part"))
}

/// Lowercase hex SHA-256 of `data`.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// First 64-hex-digit token of a `sha256sum` line.
#[must_use]
pub fn parse_sha256_file(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    let ok = token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit());
    ok.then(|| token.to_ascii_lowercase())
}

/// Hash a file without loading it into memory.
pub fn sha256_file(path: &Path) -> Result<String, UpdateError> {
    let file = std::fs::File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub fn write_marker(digest: &str, size: u64) -> Result<(), UpdateError> {
    std::fs::write(marker_path(), format!("{digest}\n{size}"))?;
    Ok(())
}

fn write_marker_files(exe: &Path, hook: Option<&Path>) -> Result<(), UpdateError> {
    let exe_digest = sha256_file(exe)?;
    let exe_size = std::fs::metadata(exe)?.len();
    let mut text = format!("{exe_digest}\n{exe_size}");
    if let Some(hook) = hook {
        let name = hook
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| bad_package("hook name"))?;
        let digest = sha256_file(hook)?;
        let size = std::fs::metadata(hook)?.len();
        text.push_str(&format!("\n{name}\n{digest}\n{size}"));
    }
    std::fs::write(marker_path(), text)?;
    Ok(())
}

fn bad_package(what: &str) -> UpdateError {
    UpdateError::Http(nooksill_core::i18n::fmt(
        "The update package is invalid: {0}",
        &[what],
    ))
}

/// Extract the portable zip next to the running exe.
///
/// Only the root `NookSill.exe` and one `nooksill-menu-hook*.dll` are allowed;
/// archive paths are never used to build the destination path.
pub fn unpack_archive(archive: &Path) -> Result<PathBuf, UpdateError> {
    let (exe, hook) = unpack_into(archive, &staging_path(), &staged_hook_path())?;
    write_marker_files(&exe, hook.as_deref())?;
    Ok(exe)
}

fn unpack_into(
    archive: &Path,
    exe: &Path,
    staged_hook: &Path,
) -> Result<(PathBuf, Option<PathBuf>), UpdateError> {
    let file = std::fs::File::open(archive)?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|_| bad_package("zip"))?;
    let mut exe_index = None;
    let mut hook_index = None;
    let mut hook_name = None;
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| bad_package("entry"))?;
        if !entry.is_file() {
            continue;
        }
        let Ok(entry_name) = entry.name() else {
            continue;
        };
        let name = Path::new(entry_name.as_ref())
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if name.eq_ignore_ascii_case("NookSill.exe") {
            if entry.size() > MAX_EXE_BYTES {
                return Err(bad_package("exe size"));
            }
            exe_index = Some(index);
        } else if name.to_lowercase().starts_with("nooksill-menu-hook")
            && name.to_lowercase().ends_with(".dll")
        {
            if entry.size() > MAX_HOOK_BYTES {
                return Err(bad_package("hook size"));
            }
            hook_index = Some(index);
            hook_name = Some(name.to_owned());
        }
    }
    let exe_index = exe_index.ok_or_else(|| bad_package("exe missing"))?;
    let _ = std::fs::remove_file(exe);
    extract(&mut zip, exe_index, exe)?;
    let hook = if let Some(index) = hook_index {
        let _ = std::fs::remove_file(staged_hook);
        extract(&mut zip, index, staged_hook)?;
        let dest = exe
            .parent()
            .map(|dir| dir.join(hook_name.as_deref().unwrap_or("hook.dll")));
        let mut dest = dest.ok_or_else(|| bad_package("hook path"))?;
        if dest.exists() {
            let stem = Path::new(hook_name.as_deref().unwrap_or("hook.dll"))
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("nooksill-menu-hook");
            let mut n = 2;
            loop {
                dest = exe
                    .parent()
                    .map(|dir| dir.join(format!("{stem}-{n}.dll")))
                    .ok_or_else(|| bad_package("hook path"))?;
                if !dest.exists() {
                    break;
                }
                n += 1;
            }
        }
        std::fs::rename(staged_hook, &dest)?;
        // The loader trusts the digest it first saw; a swapped DLL must refresh it.
        if let Ok(digest) = sha256_file(&dest) {
            let _ = nooksill_core::hook_trust::write(&digest);
        }
        Some(dest)
    } else {
        None
    };
    Ok((exe.to_path_buf(), hook))
}

fn extract(
    zip: &mut ZipArchive<BufReader<std::fs::File>>,
    index: usize,
    dest: &Path,
) -> Result<(), UpdateError> {
    let mut entry = zip.by_index(index).map_err(|_| bad_package("entry"))?;
    let mut out = std::fs::File::create(dest)?;
    let copied = std::io::copy(&mut entry, &mut out)?;
    if copied != entry.size() {
        let _ = std::fs::remove_file(dest);
        return Err(bad_package("short entry"));
    }
    Ok(())
}

/// Recheck the staged bytes against the marker before any swap script runs.
pub fn verify_staged(staged: &Path) -> Result<(), UpdateError> {
    fn missing() -> UpdateError {
        UpdateError::Http(
            nooksill_core::i18n::t("The update marker is missing; refusing to install").to_owned(),
        )
    }
    fn corrupt() -> UpdateError {
        UpdateError::Http(
            nooksill_core::i18n::t("The update marker is corrupt; refusing to install").to_owned(),
        )
    }
    let raw = std::fs::read_to_string(marker_path()).map_err(|_| missing())?;
    let mut lines = raw.lines();
    let expected = lines.next().ok_or_else(corrupt)?;
    let size: u64 = lines
        .next()
        .ok_or_else(corrupt)?
        .trim()
        .parse()
        .map_err(|_| corrupt())?;
    let len = std::fs::metadata(staged)?.len();
    if len != size {
        let _ = std::fs::remove_file(staged);
        return Err(UpdateError::Http(
            nooksill_core::i18n::t("The update package has the wrong size; refusing to install")
                .to_owned(),
        ));
    }
    let actual = sha256_file(staged)?;
    if actual != expected.trim() {
        let _ = std::fs::remove_file(staged);
        return Err(UpdateError::Checksum {
            expected: expected.trim().to_owned(),
            actual,
        });
    }
    verify_hook(staged, &mut lines)?;
    Ok(())
}

fn verify_hook<'a>(
    staged: &Path,
    lines: &mut impl Iterator<Item = &'a str>,
) -> Result<(), UpdateError> {
    let Some(name) = lines.next() else {
        return Ok(());
    };
    let Some(digest) = lines.next() else {
        return Err(UpdateError::Http(
            nooksill_core::i18n::t("The update marker is corrupt; refusing to install").to_owned(),
        ));
    };
    let size: u64 = lines
        .next()
        .and_then(|raw| raw.trim().parse().ok())
        .ok_or_else(|| {
            UpdateError::Http(
                nooksill_core::i18n::t("The update marker is corrupt; refusing to install")
                    .to_owned(),
            )
        })?;
    if Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name) {
        return Err(bad_package("hook name"));
    }
    let hook = staged
        .parent()
        .map(|dir| dir.join(name))
        .ok_or_else(|| bad_package("hook path"))?;
    let len = std::fs::metadata(&hook)?.len();
    if len != size {
        let _ = std::fs::remove_file(&hook);
        return Err(UpdateError::Http(
            nooksill_core::i18n::t("The update package has the wrong size; refusing to install")
                .to_owned(),
        ));
    }
    let actual = sha256_file(&hook)?;
    if actual != digest.trim() {
        let _ = std::fs::remove_file(&hook);
        return Err(UpdateError::Checksum {
            expected: digest.trim().to_owned(),
            actual,
        });
    }
    Ok(())
}

/// Rename the verified partial file onto the staging path, same volume.
pub fn finalize(part: &Path) -> Result<PathBuf, UpdateError> {
    let target = staging_path();
    std::fs::rename(part, &target)?;
    Ok(target)
}

/// Rename the verified archive onto its staging path.
pub fn finalize_archive(part: &Path) -> Result<PathBuf, UpdateError> {
    let target = archive_path();
    let _ = std::fs::remove_file(&target);
    std::fs::rename(part, &target)?;
    Ok(target)
}

/// Swap the staged exe in on next start.
///
/// A running exe cannot overwrite itself on Windows, so a detached `cmd`
/// waits for this process to exit, moves the file and (only for a manual update)
/// starts it again. The script deletes itself afterwards; if the move fails the
/// old exe is untouched.
pub fn swap_script(staged: &Path, restart: bool) -> Result<(), UpdateError> {
    verify_staged(staged)?;
    let current = std::env::current_exe()?;
    let script = std::env::temp_dir().join("nooksill-update.cmd");
    let body = script_body_hook(&current, staged, None, restart);
    std::fs::write(&script, body)?;
    crate::restart::spawn_hidden_script(&script)?;
    Ok(())
}

pub(crate) fn script_body_hook(
    current: &Path,
    staged: &Path,
    hook: Option<(&Path, &Path)>,
    restart: bool,
) -> String {
    let exe_name = current
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("nooksill-dock.exe");
    let relaunch = if restart {
        format!("start \"\" \"{current}\"\r\n", current = current.display())
    } else {
        String::new()
    };
    let hook_move = hook.map_or_else(String::new, |(src, dst)| {
        format!(
            "if exist \"{src}\" move /Y \"{src}\" \"{dst}\" >nul\r\n",
            src = src.display(),
            dst = dst.display()
        )
    });
    format!(
        "@echo off\r\n\
         :wait\r\n\
         tasklist /FI \"IMAGENAME eq {exe_name}\" 2>nul | find /I \"{exe_name}\" >nul\r\n\
         if not errorlevel 1 (\r\n\
         \tping -n 2 127.0.0.1 >nul\r\n\
         \tgoto wait\r\n\
         )\r\n\
         move /Y \"{staged}\" \"{current}\" >nul\r\n\
         {hook_move}\
         {relaunch}\
         del \"%~f0\"\r\n",
        staged = staged.display(),
        current = current.display(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn portable_zip_unpacks_only_known_entries() {
        let dir = std::env::temp_dir().join(format!("nooksill-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("update.zip");
        {
            let file = std::fs::File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("NookSill.exe", options).unwrap();
            zip.write_all(b"new exe").unwrap();
            zip.start_file("nooksill-menu-hook-2.0.1.dll", options)
                .unwrap();
            zip.write_all(b"new hook").unwrap();
            zip.start_file("../ignored.txt", options).unwrap();
            zip.write_all(b"ignored").unwrap();
            zip.finish().unwrap();
        }
        let exe = dir.join("NookSill.update.exe");
        let hook = dir.join("NookSill.update.hook.dll");
        let (out, hook_dest) = unpack_into(&archive, &exe, &hook).expect("unpacks");
        assert_eq!(std::fs::read(&out).unwrap(), b"new exe");
        let hook_dest = hook_dest.expect("hook extracted");
        assert_eq!(
            hook_dest.file_name().unwrap(),
            "nooksill-menu-hook-2.0.1.dll"
        );
        assert_eq!(std::fs::read(&hook_dest).unwrap(), b"new hook");
        assert!(!dir.join("ignored.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
