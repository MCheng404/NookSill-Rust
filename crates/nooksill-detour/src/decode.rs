//! Minimal x64 instruction length decoding for inline hooks.
//!
//! Only the encodings a hook may meet in the first bytes of a function are
//! accepted; anything unknown decodes to `None` so the caller refuses to patch
//! instead of cutting an instruction in half.

/// One decoded instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insn {
    pub len: usize,
    /// Offset of a RIP-relative displacement inside the instruction.
    pub rip_disp: Option<usize>,
}

/// Decode the instruction at the start of `code`.
pub fn decode_one(code: &[u8]) -> Option<Insn> {
    let mut at = 0_usize;
    let mut rex = 0_u8;
    loop {
        match *code.get(at)? {
            byte @ 0x40..=0x4F => {
                rex = byte;
                at += 1;
            }
            0x66 | 0x67 | 0xF2 | 0xF3 | 0x2E | 0x36 | 0x3E | 0x26 | 0x64 | 0x65 => at += 1,
            _ => break,
        }
    }
    let opcode = *code.get(at)?;
    at += 1;
    let (modrm, immediate) = match opcode {
        0x0F => {
            let second = *code.get(at)?;
            at += 1;
            match second {
                0x38 => (true, 0),
                0x3A => (true, 1),
                0x05 | 0x06 | 0x07 | 0x08 | 0x09 | 0x0B | 0x0E | 0x30..=0x37 => (false, 0),
                0x80..=0xC7 => (true, 0),
                0x00..=0x04 | 0x0A | 0x0C | 0x0D | 0x10..=0x2F | 0x40..=0x7F => (true, 0),
                _ => return None,
            }
        }
        0x50..=0x5F | 0x90..=0x9F | 0xC3 | 0xC9 | 0xCB | 0xCC | 0xF4 | 0xF5 | 0xF8..=0xFD => {
            (false, 0)
        }
        0xB0..=0xB7
        | 0x6A
        | 0xA8
        | 0x04
        | 0x0C
        | 0x14
        | 0x1C
        | 0x24
        | 0x2C
        | 0x34
        | 0x3C
        | 0x70..=0x7F
        | 0xE0..=0xE7
        | 0xEB => (false, 1),
        0xB8..=0xBF => (false, if rex & 8 == 0 { 4 } else { 8 }),
        0xC2 | 0xCA => (false, 2),
        0xC8 => (false, 3),
        0x68 | 0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D | 0xE8 | 0xE9 => (false, 4),
        0x69 | 0x81 => (true, 4),
        0x6B | 0x80..=0x83 | 0xC0..=0xC1 | 0xC6 => (true, 1),
        0xC7 => (true, 4),
        0x84..=0x8F | 0xD0..=0xD3 | 0xFE | 0xFF | 0x63 => (true, 0),
        0xF6 | 0xF7 => (true, 0),
        _ => return None,
    };
    let mut rip_disp = None;
    if modrm {
        let byte = *code.get(at)?;
        at += 1;
        let mode = byte >> 6;
        let rm = byte & 7;
        if mode != 3 {
            if rm == 4 {
                let sib = *code.get(at)?;
                at += 1;
                if mode == 0 && sib & 7 == 5 {
                    at += 4;
                }
            }
            match mode {
                0 if rm == 5 => {
                    rip_disp = Some(at);
                    at += 4;
                }
                1 => at += 1,
                2 => at += 4,
                _ => {}
            }
        }
        // `F6 /0` and `F7 /0` carry an immediate that the generic table lacks.
        let group_immediate = matches!(opcode, 0xF6 | 0xF7) && (byte >> 3) & 7 == 0;
        if group_immediate {
            at += if opcode == 0xF6 { 1 } else { 4 };
        }
    }
    at += immediate;
    (at <= code.len()).then_some(Insn { len: at, rip_disp })
}

/// Smallest whole-instruction span that covers at least `min` bytes.
pub fn span(code: &[u8], min: usize) -> Option<(usize, Vec<Insn>)> {
    let mut total = 0_usize;
    let mut insns = Vec::new();
    while total < min {
        let insn = decode_one(&code[total..])?;
        total += insn.len;
        insns.push(insn);
    }
    Some((total, insns))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prologue_decodes_to_whole_instructions() {
        // mov [rsp+0x10], rbx / push rdi / sub rsp, 0x28
        let code = [0x48, 0x89, 0x5C, 0x24, 0x10, 0x57, 0x48, 0x83, 0xEC, 0x28];
        let (total, insns) = span(&code, 8).expect("span");
        assert_eq!(total, 10);
        assert_eq!(insns.len(), 3);
        assert!(insns.iter().all(|insn| insn.rip_disp.is_none()));
    }

    #[test]
    fn a_rip_relative_operand_is_reported() {
        // mov rax, [rip+0x100]
        let code = [0x48, 0x8B, 0x05, 0x00, 0x01, 0x00, 0x00];
        let insn = decode_one(&code).expect("insn");
        assert_eq!(insn.len, 7);
        assert_eq!(insn.rip_disp, Some(3));
    }

    #[test]
    fn a_short_span_grows_to_cover_the_patch() {
        let code = [0x57; 16];
        let (total, insns) = span(&code, 12).expect("span");
        assert_eq!(total, 12);
        assert_eq!(insns.len(), 12);
    }

    #[test]
    fn an_unknown_opcode_is_refused() {
        assert_eq!(decode_one(&[0xD4, 0x00]), None);
        assert_eq!(decode_one(&[]), None);
    }

    #[test]
    fn an_immediate_group_decodes() {
        // test byte ptr [rcx], 0x01
        let code = [0xF6, 0x01, 0x01];
        assert_eq!(decode_one(&code).map(|insn| insn.len), Some(3));
    }
}
