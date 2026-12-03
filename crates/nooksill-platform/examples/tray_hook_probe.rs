//! Diagnostics for notification-icon discovery.
//!
//! Compares the Shell_NotifyIcon hook snapshot with UIA discovery and prints
//! which source supplied each merged icon. Run with `--no-uia` to inspect only
//! the hook cache.

use nooksill_platform::tray_ui::{cache, legacy, registry, TrayUiIcon};

fn key(label: &str) -> String {
    label
        .lines()
        .next()
        .unwrap_or_default()
        .split(" - ")
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

fn print_icon(tag: &str, icon: &TrayUiIcon) {
    println!(
        "[{tag}] label={:?} pid={} exe={:?} icon={} owner={} callback={}:{} rect={:?}",
        icon.label,
        icon.pid,
        icon.exe,
        icon.bitmap.is_some(),
        icon.owner_hwnd,
        icon.callback_message,
        icon.callback_id,
        icon.rect
    );
}

fn main() {
    let no_registry = std::env::args().any(|arg| arg == "--no-registry");
    let force_legacy = std::env::args().any(|arg| arg == "--legacy");
    let force_registry = std::env::args().any(|arg| arg == "--registry");
    nooksill_platform::tray_ui::refresh();
    let hook = cache::enumerate().unwrap_or_default();
    println!("=== Hook snapshot ===");
    println!("sequence={} count={}", cache::sequence(), hook.len());
    for icon in &hook {
        print_icon("HOOK", icon);
    }

    let (source, found) = if no_registry {
        ("None", Vec::new())
    } else if force_legacy {
        ("Legacy", legacy::discover().unwrap_or_default())
    } else if force_registry {
        ("Registry", registry::discover().unwrap_or_default())
    } else {
        let legacy = legacy::discover().unwrap_or_default();
        if legacy.is_empty() {
            ("Registry", registry::discover().unwrap_or_default())
        } else {
            ("Legacy", legacy)
        }
    };
    if source != "None" {
        println!("=== {source} discovery ===");
        println!("count={}", found.len());
        for icon in &found {
            print_icon(source, icon);
        }
    }

    let mut merged = hook.clone();
    for icon in &found {
        if !merged
            .iter()
            .any(|known| key(&known.label) == key(&icon.label))
        {
            merged.push(icon.clone());
        }
    }
    let registry_only = merged
        .iter()
        .filter(|icon| !hook.iter().any(|h| key(&h.label) == key(&icon.label)))
        .count();
    println!("=== Merged ===");
    println!(
        "count={} hook={} registry_only={} with_exe={} with_icon={}",
        merged.len(),
        hook.len(),
        registry_only,
        merged.iter().filter(|icon| icon.exe.is_some()).count(),
        merged.iter().filter(|icon| icon.bitmap.is_some()).count()
    );
    for icon in &merged {
        let tag = if hook.iter().any(|h| key(&h.label) == key(&icon.label)) {
            "HOOK"
        } else if source == "Legacy" {
            "LEGACY"
        } else {
            "REG"
        };
        print_icon(tag, icon);
    }
}
