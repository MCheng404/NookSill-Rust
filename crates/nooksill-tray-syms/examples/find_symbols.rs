//! Diagnose which symbol names a module's PDB really carries.
//!
//! Usage: cargo run -p nooksill-tray-syms --example find_symbols -- <dll> <pdb dir> <keyword>

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(dll), Some(dir), Some(keyword)) = (args.get(1), args.get(2), args.get(3)) else {
        eprintln!("usage: find_symbols <dll> <pdb dir> <keyword>");
        return;
    };
    match nooksill_tray_syms::enumerate(Path::new(dll), Path::new(dir)) {
        Ok(symbols) => {
            println!("enumerated {} symbols", symbols.len());
            let mut hits = 0;
            for (name, address) in symbols.iter() {
                if name.contains(keyword.as_str()) {
                    hits += 1;
                    if hits <= 20 {
                        println!("  {address:#x} {name}");
                    }
                }
            }
            println!("matches: {hits}");
        }
        Err(error) => eprintln!("enumerate failed: {error}"),
    }
}
