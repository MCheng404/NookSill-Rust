//! System font loading: Segoe UI for Latin, a CJK system face as fallback.
//!
//! egui's bundled fonts carry no CJK glyphs, so without a system face the UI
//! renders tofu boxes while the AccessKit tree and tests still pass. The CJK
//! face is appended, not prepended: Microsoft YaHei also has Latin glyphs and
//! would otherwise replace Segoe UI / Consolas everywhere. Font bytes are read
//! once per process and shared by every `egui::Context`.

use std::sync::{Arc, OnceLock};

/// One copy of each font's bytes, shared by contexts (rescale rebuilds them).
static CJK: OnceLock<Option<Arc<egui::FontData>>> = OnceLock::new();
static LATIN: OnceLock<Option<Arc<egui::FontData>>> = OnceLock::new();
static MONO: OnceLock<Option<Arc<egui::FontData>>> = OnceLock::new();

/// System fonts tried in priority order; the first readable one is used.
const CJK_CANDIDATES: &[(&str, u32)] = &[
    (r"C:\Windows\Fonts\msyh.ttc", 0),   // Microsoft YaHei
    (r"C:\Windows\Fonts\msyhbd.ttc", 0), // Microsoft YaHei Bold
    (r"C:\Windows\Fonts\Deng.ttf", 0),   // DengXian
    (r"C:\Windows\Fonts\simhei.ttf", 0), // SimHei
    (r"C:\Windows\Fonts\simsun.ttc", 0), // SimSun
];
const LATIN_PATH: &str = r"C:\Windows\Fonts\segoeui.ttf";
const MONO_PATH: &str = r"C:\Windows\Fonts\consola.ttf";

fn load_cjk() -> Option<Arc<egui::FontData>> {
    let (path, index) = CJK_CANDIDATES
        .iter()
        .find(|(p, _)| std::path::Path::new(p).is_file())?;
    let bytes = std::fs::read(path).ok()?;
    let mut data = egui::FontData::from_owned(bytes);
    data.index = *index; // face index inside a TTC collection
    Some(Arc::new(data))
}

fn load_plain(path: &str) -> Option<Arc<egui::FontData>> {
    if !std::path::Path::new(path).is_file() {
        return None;
    }
    Some(Arc::new(egui::FontData::from_owned(
        std::fs::read(path).ok()?,
    )))
}

/// Builds the font definitions; the boolean says whether a CJK face was found.
fn definitions() -> (egui::FontDefinitions, bool) {
    let mut fonts = egui::FontDefinitions::default();

    if let Some(data) = LATIN.get_or_init(|| load_plain(LATIN_PATH)).as_ref() {
        fonts.font_data.insert("segoe-ui".to_owned(), data.clone());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe-ui".to_owned());
    }
    if let Some(data) = MONO.get_or_init(|| load_plain(MONO_PATH)).as_ref() {
        fonts.font_data.insert("consola".to_owned(), data.clone());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "consola".to_owned());
    }

    let Some(cjk) = CJK.get_or_init(load_cjk).as_ref() else {
        return (fonts, false);
    };
    fonts.font_data.insert("system-cjk".to_owned(), cjk.clone());
    // Append: egui falls through to this face only when the Latin face lacks
    // the glyph, which is exactly the CJK case.
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("system-cjk".to_owned());
    }
    (fonts, true)
}

/// Installs the system fonts, returning false when no CJK face was found.
pub fn install_cjk(ctx: &egui::Context) -> bool {
    let (fonts, has_cjk) = definitions();
    ctx.set_fonts(fonts);
    has_cjk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_file_is_discoverable_on_this_machine() {
        // Diagnostic only: a missing font renders tofu, which no test can see.
        let found = CJK_CANDIDATES
            .iter()
            .any(|(p, _)| std::path::Path::new(p).is_file());
        eprintln!("CJK 字体可用: {found}");
    }

    #[test]
    fn font_bytes_are_shared_between_contexts() {
        let a = egui::Context::default();
        let b = egui::Context::default();
        if !install_cjk(&a) || !install_cjk(&b) {
            eprintln!("no CJK font on this machine; skip");
            return;
        }
        let data = CJK.get().unwrap().as_ref().unwrap();
        let refs = Arc::strong_count(data);
        eprintln!("shared CJK font refs: {refs}");
        assert!(refs >= 3, "static + 2 contexts must share one Arc");
    }

    #[test]
    fn latin_faces_come_before_the_cjk_fallback() {
        let (defs, has_cjk) = definitions();
        {
            let families = defs.families;
            let proportional = families[&egui::FontFamily::Proportional].clone();
            let mono = families[&egui::FontFamily::Monospace].clone();
            if std::path::Path::new(LATIN_PATH).is_file() {
                assert_eq!(proportional.first().map(String::as_str), Some("segoe-ui"));
            }
            if std::path::Path::new(MONO_PATH).is_file() {
                assert_eq!(mono.first().map(String::as_str), Some("consola"));
            }
            if has_cjk {
                assert_eq!(proportional.last().map(String::as_str), Some("system-cjk"));
                assert_eq!(mono.last().map(String::as_str), Some("system-cjk"));
            }
        }
    }
}
