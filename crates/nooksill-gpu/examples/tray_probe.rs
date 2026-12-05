//! Read the explorer-side detour probe telemetry.
//!
//! Usage: cargo run -p nooksill-gpu --example tray_probe
//!
//! Start the Dock with `NOOKSILL_TRAY_SYMS=1`, open the hidden-icons flyout on
//! the taskbar, then run this. Non-zero call counts prove the detours survive
//! inside explorer.exe without touching any internal interface.

fn main() {
    let Some(reader) = nooksill_shm::SymsReader::open() else {
        eprintln!("no symbol mapping; start the Dock with NOOKSILL_TRAY_SYMS=1");
        return;
    };
    println!(
        "probe state: {} (0 untried, 1 installed, 2 refused, 3 tray module missing)",
        reader.probe_state()
    );
    println!(
        "hook calls={}  explorer seen={}  SystemTray base={:#x}  Application={:#x}",
        reader.hook_calls(),
        reader.explorer_seen(),
        reader.tray_module(),
        reader.app_current()
    );
    let (type_hr, member_hr) = (
        (reader.xaml_status() >> 16) as i32,
        reader.xaml_status() as i16 as i32,
    );
    println!(
        "XAML type={:#x} member={:#x} hr=({:#x}, {:#x})",
        reader.xaml_type_ptr(),
        reader.xaml_member_ptr(),
        type_hr as u32,
        member_hr as u32
    );
    println!(
        "Show    calls={} self={:#x}",
        reader.show_calls(),
        reader.show_self()
    );
    println!(
        "Measure calls={} self={:#x}",
        reader.measure_calls(),
        reader.measure_self()
    );
    if reader.probe_state() == 1 && reader.show_calls() == 0 {
        println!("hooks are installed; open the hidden-icons flyout to trigger them");
    }
}
