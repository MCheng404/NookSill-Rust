//! Publish the internal tray symbol RVAs and read them back.
//!
//! Usage: NOOKSILL_TRAY_SYMS=1 cargo run -p nooksill-gpu --example tray_syms_publish
//!
//! Prints what the injected copies would see; nothing is injected and no
//! explorer code is touched.

use nooksill_core::tray_syms::LABELS;

fn main() {
    nooksill_gpu::tray_syms::publish_if_enabled();
    let Some(reader) = nooksill_shm::SymsReader::open() else {
        eprintln!("no symbol mapping");
        return;
    };
    println!("published slots: {}", reader.count());
    for (index, label) in LABELS.iter().enumerate() {
        match reader.rva(index) {
            Some(rva) => println!("{rva:#010x}  {label}"),
            None => println!("----------  {label}"),
        }
    }
}
