//! Trust-on-first-use digest for the hook DLL that is injected into every GUI
//! process.
//!
//! The loader cannot verify a signature, so it remembers the digest of the
//! first DLL it accepted and refuses a different one afterwards. Deleting the
//! record re-opens trust for the next launch.

use std::path::PathBuf;

/// Where the accepted digest is remembered.
#[must_use]
pub fn trust_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("NookSill")
            .join("menu-hook.sha256");
    }
    PathBuf::from("NookSill").join("menu-hook.sha256")
}

/// Accepted digest as 64 lowercase hex characters.
#[must_use]
pub fn read() -> Option<String> {
    normalize(&std::fs::read_to_string(trust_path()).ok()?)
}

/// Record `digest` as the accepted one, replacing any earlier record.
pub fn write(digest: &str) -> std::io::Result<()> {
    let path = trust_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, format!("{digest}\n"))
}

/// Accept only a well-formed digest; anything else reads as "not recorded".
fn normalize(raw: &str) -> Option<String> {
    let hex = raw.trim().to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(hex)
}

/// Lowercase hex of a 32 byte digest.
#[must_use]
pub fn to_hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_round_trips_through_hex() {
        let mut digest = [0_u8; 32];
        digest[0] = 0x0A;
        digest[31] = 0xFF;
        let hex = to_hex(&digest);
        assert_eq!(hex.len(), 64);
        assert!(hex.starts_with("0a"));
        assert!(hex.ends_with("ff"));
        assert_eq!(normalize(&hex), Some(hex.clone()));
    }

    #[test]
    fn a_malformed_record_is_not_trusted() {
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("abc"), None);
        assert_eq!(normalize(&"z".repeat(64)), None);
    }

    #[test]
    fn surrounding_whitespace_and_case_are_ignored() {
        let hex = "a".repeat(64);
        assert_eq!(normalize(&format!("  {}\n", "A".repeat(64))), Some(hex));
    }
}
