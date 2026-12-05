//! Print the merged tray icons exactly as the panel sees them.
//!
//! Usage: cargo run -p nooksill-platform --example tray_labels
//!
//! Read-only: no hook, no injection, no taskbar click.

fn main() {
    let apps = nooksill_platform::taskbar_apps::enumerate().unwrap_or_default();
    match nooksill_platform::tray_ui::uia::discover(&apps) {
        Ok(icons) => {
            println!("--- UIA only: {} icons ---", icons.len());
            for icon in icons {
                println!("label={:?} pid={} exe={:?}", icon.label, icon.pid, icon.exe);
            }
        }
        Err(error) => eprintln!("uia failed: {error:?}"),
    }
    match nooksill_platform::tray_ui::enumerate() {
        Ok(icons) => {
            println!("{} icons", icons.len());
            for icon in icons {
                println!(
                    "label={:?} pid={} exe={:?} rect={:?}",
                    icon.label, icon.pid, icon.exe, icon.rect
                );
            }
        }
        Err(error) => eprintln!("enumerate failed: {error:?}"),
    }
}
