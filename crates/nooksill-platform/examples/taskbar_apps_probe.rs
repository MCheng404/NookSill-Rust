//! Print the taskbar application snapshot used by the tray panel.

use nooksill_platform::taskbar_apps;

fn main() {
    match taskbar_apps::enumerate() {
        Ok(apps) => {
            println!("count={}", apps.len());
            for app in apps {
                println!(
                    "label={:?} pid={} hwnd={} exe={:?} icon={} aid={:?}",
                    app.display_label(),
                    app.pid,
                    app.hwnd,
                    app.exe,
                    app.bitmap.is_some(),
                    app.aid
                );
            }
        }
        Err(e) => println!("error={e}"),
    }
}
