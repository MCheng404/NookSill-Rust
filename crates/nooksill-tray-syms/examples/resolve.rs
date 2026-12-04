//! Resolve the internal tray symbols of the installed modules.
//!
//! Usage: cargo run -p nooksill-tray-syms --example resolve -- <dll> <cache root>
//!        cargo run -p nooksill-tray-syms --example resolve -- --all <cache root>
//!
//! Downloads the matching PDB on first use and caches both the PDB and the
//! resolved RVA table under `<cache root>/<guid><age>/`.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let table = if args.get(1).map(String::as_str) == Some("--all") {
        let Some(root) = args.get(2) else {
            eprintln!("usage: resolve --all <cache root>");
            return;
        };
        nooksill_tray_syms::resolve_all(Path::new(root))
    } else {
        let (Some(dll), Some(root)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: resolve <dll> <cache root> | resolve --all <cache root>");
            return;
        };
        nooksill_tray_syms::resolve(Path::new(dll), Path::new(root))
    };
    let table = match table {
        Ok(table) => table,
        Err(error) => {
            eprintln!("resolve failed: {error}");
            return;
        }
    };
    for id in &table.ids {
        println!("pdb {} age {}", id.guid, id.age);
    }
    for (module, targets) in nooksill_tray_syms::MODULES {
        println!("--- {module} ---");
        for (label, parts) in targets.iter().copied() {
            match table.rva(label) {
                Some(rva) => println!("ok   rva={rva:#x}  {label}"),
                None => println!("MISS {label}  ({})", parts.join(" | ")),
            }
        }
    }
    println!(
        "resolved {}/{}",
        table.resolved(),
        nooksill_core::tray_syms::LABELS.len()
    );
}
