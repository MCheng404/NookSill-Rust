//! Show how the detour decoder reads a function prologue, without patching it.
//!
//! Usage: cargo run -p nooksill-detour --example inspect_target -- <dll> <rva> [<rva> ...]
//!
//! Only the file is read, so this is safe to run on any module.

use nooksill_detour::decode;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(dll) = args.get(1) else {
        eprintln!("usage: inspect_target <dll> <rva> [<rva> ...]");
        return;
    };
    let bytes = match std::fs::read(dll) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("read failed: {error}");
            return;
        }
    };
    for rva in args.iter().skip(2) {
        let Ok(rva) = usize::from_str_radix(rva.trim_start_matches("0x"), 16) else {
            eprintln!("bad rva: {rva}");
            continue;
        };
        let Some(offset) = file_offset(&bytes, rva) else {
            println!("rva {rva:#x}: no section covers it");
            continue;
        };
        let prologue = &bytes[offset..offset + 28];
        println!("=== rva {rva:#x} (file {offset:#x}) ===");
        print!("bytes:");
        for byte in &prologue[..16] {
            print!(" {byte:02X}");
        }
        println!();
        let mut at = 0;
        while at < 20 {
            match decode::decode_one(&prologue[at..]) {
                Some(insn) => {
                    println!(
                        "  +{at:<3} len={:<2} rip={:?}",
                        insn.len,
                        insn.rip_disp.map(|d| at + d)
                    );
                    at += insn.len;
                }
                None => {
                    println!("  +{at:<3} UNDECODABLE");
                    break;
                }
            }
        }
        match decode::span(prologue, 12) {
            Some((total, insns)) => {
                println!("span(12) = {total} bytes, {} instructions", insns.len())
            }
            None => println!("span(12) = FAILED"),
        }
    }
}

fn file_offset(bytes: &[u8], rva: usize) -> Option<usize> {
    let pe = u32::from_le_bytes(bytes.get(0x3C..0x40)?.try_into().ok()?) as usize;
    let sections = u16::from_le_bytes(bytes.get(pe + 6..pe + 8)?.try_into().ok()?) as usize;
    let optional = u16::from_le_bytes(bytes.get(pe + 20..pe + 22)?.try_into().ok()?) as usize;
    let table = pe + 24 + optional;
    for index in 0..sections {
        let at = table + index * 40;
        let virtual_size =
            u32::from_le_bytes(bytes.get(at + 8..at + 12)?.try_into().ok()?) as usize;
        let virtual_address =
            u32::from_le_bytes(bytes.get(at + 12..at + 16)?.try_into().ok()?) as usize;
        let raw_size = u32::from_le_bytes(bytes.get(at + 16..at + 20)?.try_into().ok()?) as usize;
        let raw_pointer =
            u32::from_le_bytes(bytes.get(at + 20..at + 24)?.try_into().ok()?) as usize;
        if rva >= virtual_address && rva < virtual_address + virtual_size.max(raw_size) {
            return Some(raw_pointer + (rva - virtual_address));
        }
    }
    None
}
