//! Resolve the internal tray symbols of the installed SystemTray.dll.
//!
//! Usage: cargo run -p nooksill-tray-syms --example resolve -- <dll> <cache root>
//!
//! Downloads the matching PDB on first use and caches both the PDB and the
//! resolved RVA table under `<cache root>/<guid><age>/`.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(dll), Some(root)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: resolve <SystemTray.dll> <cache root>");
        return;
    };
    match nooksill_tray_syms::resolve(Path::new(dll), Path::new(root)) {
        Ok(table) => {
            println!("pdb {} age {}", table.id.guid, table.id.age);
            for (label, parts) in nooksill_tray_syms::TARGETS {
                match table.rva(label) {
                    Some(rva) => println!("ok   rva={rva:#x}  {label}"),
                    None => println!("MISS {label}  ({})", parts.join(" | ")),
                }
            }
            println!(
                "resolved {}/{}",
                table.resolved(),
                nooksill_tray_syms::TARGETS.len()
            );
        }
        Err(error) => eprintln!("resolve failed: {error}"),
    }
}
