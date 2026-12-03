//! Display formatting for Dock item names.

/// Name shown in the hover bubble, with an optional trailing suffix removed.
///
/// Only a short ASCII alphanumeric suffix containing a letter counts as an
/// extension, so version strings such as `v2.0` stay intact.
#[must_use]
pub fn display_name(name: &str, strip_ext: bool) -> &str {
    if !strip_ext {
        return name;
    }
    let Some(dot) = name.rfind('.') else {
        return name;
    };
    if dot == 0 || dot + 1 >= name.len() {
        return name;
    }
    let ext = &name[dot + 1..];
    if ext.len() > 8 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return name;
    }
    if !ext.bytes().any(|b| b.is_ascii_alphabetic()) {
        return name;
    }
    &name[..dot]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_common_executable_suffixes() {
        assert_eq!(display_name("chrome.exe", true), "chrome");
        assert_eq!(display_name("Note.EXE", true), "Note");
        assert_eq!(display_name("app.7z", true), "app");
        assert_eq!(display_name("tool.vbs", true), "tool");
    }

    #[test]
    fn keeps_names_without_a_suffix() {
        assert_eq!(display_name("Google Chrome", true), "Google Chrome");
        assert_eq!(display_name("v2.0", true), "v2.0");
        assert_eq!(display_name("release.2024", true), "release.2024");
        assert_eq!(display_name(".gitignore", true), ".gitignore");
        assert_eq!(display_name("trailing.", true), "trailing.");
        assert_eq!(display_name("名字.中文", true), "名字.中文");
        assert_eq!(display_name("a.123456789", true), "a.123456789");
    }

    #[test]
    fn keeps_the_full_name_when_disabled() {
        assert_eq!(display_name("chrome.exe", false), "chrome.exe");
        assert_eq!(display_name("v2.0", false), "v2.0");
    }
}
