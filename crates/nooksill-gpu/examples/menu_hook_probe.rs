fn main() {
    let report = nooksill_gpu::menu_hook::probe();
    println!("path={}", report.path.display());
    println!("ok={} reason={}", report.ok, report.reason);
    println!(
        "machine=0x{:04X} installed={}",
        report.machine, report.installed
    );
    let hash: String = report.sha256.iter().map(|b| format!("{b:02x}")).collect();
    println!("sha256={hash}");
    if let Some(info) = report.info {
        println!(
            "magic=0x{:08X} version={} caps=0x{:08X} reserved={}",
            info.magic, info.version, info.caps, info.reserved
        );
    }
    if !report.ok {
        std::process::exit(1);
    }
}
