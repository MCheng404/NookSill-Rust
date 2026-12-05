//! Minimal x64 inline hooks for reading internal interfaces inside another
//! process.
//!
//! The hook writes `mov rax, detour; jmp rax` over the first whole instructions
//! of the target and keeps the stolen bytes in a trampoline. RIP-relative
//! operands are relocated into the trampoline, and any encoding the decoder
//! does not know makes the install fail instead of patching blindly.

pub mod decode;

use windows::Win32::System::Memory::{
    VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE,
    PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
};

/// Absolute jump: `mov rax, imm64` then `jmp rax`.
const PATCH_LEN: usize = 12;
const TRAMPOLINE_LEN: usize = 64;

/// Failure modes of an install or removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DetourError {
    #[error("the target is not decodable at the patch length")]
    Decode,
    #[error("the trampoline could not be allocated")]
    Alloc,
    #[error("the target memory could not be made writable")]
    Protect,
}

/// One installed inline hook.
#[derive(Debug)]
pub struct Detour {
    target: *mut u8,
    trampoline: *mut u8,
    stolen: Vec<u8>,
}

// SAFETY: the hook owns its trampoline and only touches it through raw
// pointers that stay valid until `remove`; callers keep the instance in one
// thread.
unsafe impl Send for Detour {}

impl Detour {
    /// Patch `target` so calls land in `detour`; `original` returns the
    /// trampoline that still runs the unhooked code.
    ///
    /// # Safety
    ///
    /// `target` must be the entry of a real x64 function and `detour` must
    /// have the same signature.
    pub unsafe fn install(target: *mut u8, detour: *const u8) -> Result<Self, DetourError> {
        if target.is_null() || detour.is_null() {
            return Err(DetourError::Decode);
        }
        // SAFETY: the caller guarantees `target` points at readable code.
        let prologue = unsafe { std::slice::from_raw_parts(target, PATCH_LEN + 16) };
        let (span, insns) = decode::span(prologue, PATCH_LEN).ok_or(DetourError::Decode)?;
        let stolen = prologue[..span].to_vec();
        // SAFETY: a fresh executable page for the relocated prologue.
        let trampoline = unsafe {
            VirtualAlloc(
                None,
                TRAMPOLINE_LEN,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
        }
        .cast::<u8>();
        if trampoline.is_null() {
            return Err(DetourError::Alloc);
        }
        // SAFETY: the page is `TRAMPOLINE_LEN` bytes and freshly committed.
        unsafe {
            std::ptr::copy_nonoverlapping(stolen.as_ptr(), trampoline, span);
            relocate(trampoline, target, &insns);
            write_jump(trampoline.add(span), target.add(span));
        }
        let mut old = PAGE_PROTECTION_FLAGS(0);
        // SAFETY: the range covers the patched prologue only.
        let writable = unsafe {
            VirtualProtect(target.cast(), span, PAGE_EXECUTE_READWRITE, &raw mut old).is_ok()
        };
        if !writable {
            // SAFETY: the page came from VirtualAlloc above.
            unsafe {
                let _ = VirtualFree(trampoline.cast(), 0, MEM_RELEASE);
            }
            return Err(DetourError::Protect);
        }
        // SAFETY: the target is writable and `span` covers whole instructions.
        unsafe {
            write_jump(target, detour);
            for index in PATCH_LEN..span {
                target.add(index).write(0x90);
            }
            let _ = VirtualProtect(target.cast(), span, old, &raw mut old);
        }
        Ok(Self {
            target,
            trampoline,
            stolen,
        })
    }

    /// Address that runs the original function.
    #[must_use]
    pub fn original(&self) -> *mut u8 {
        self.trampoline
    }

    /// Restore the target and release the trampoline.
    ///
    /// # Safety
    ///
    /// No thread may be executing inside the detour while this runs.
    pub unsafe fn remove(&mut self) -> Result<(), DetourError> {
        if self.trampoline.is_null() {
            return Ok(());
        }
        let mut old = PAGE_PROTECTION_FLAGS(0);
        // SAFETY: the range and the bytes were captured by `install`.
        unsafe {
            if VirtualProtect(
                self.target.cast(),
                self.stolen.len(),
                PAGE_EXECUTE_READWRITE,
                &raw mut old,
            )
            .is_err()
            {
                return Err(DetourError::Protect);
            }
            std::ptr::copy_nonoverlapping(self.stolen.as_ptr(), self.target, self.stolen.len());
            let _ = VirtualProtect(self.target.cast(), self.stolen.len(), old, &raw mut old);
            let _ = VirtualFree(self.trampoline.cast(), 0, MEM_RELEASE);
        }
        self.trampoline = std::ptr::null_mut();
        Ok(())
    }
}

/// Write `mov rax, destination; jmp rax` at `at`.
unsafe fn write_jump(at: *mut u8, destination: *const u8) {
    // SAFETY: the caller guarantees `at` has 12 writable bytes.
    unsafe {
        at.write(0x48);
        at.add(1).write(0xB8);
        std::ptr::write_unaligned(at.add(2).cast::<u64>(), destination as u64);
        at.add(10).write(0xFF);
        at.add(11).write(0xE0);
    }
}

/// Rebase every RIP-relative displacement from `target` to `trampoline`.
unsafe fn relocate(trampoline: *mut u8, target: *mut u8, insns: &[decode::Insn]) {
    let mut at = 0_usize;
    for insn in insns {
        if let Some(offset) = insn.rip_disp {
            // SAFETY: the instruction and its displacement are inside `span`.
            unsafe {
                let slot = trampoline.add(at + offset);
                let original = std::ptr::read_unaligned(slot.cast::<i32>());
                let destination =
                    target as isize + at as isize + insn.len as isize + original as isize;
                let rebased = destination - (trampoline as isize + at as isize + insn.len as isize);
                std::ptr::write_unaligned(slot.cast::<i32>(), rebased as i32);
            }
        }
        at += insn.len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static CALLED: AtomicUsize = AtomicUsize::new(0);

    #[inline(never)]
    unsafe extern "system" fn add_one(value: i32) -> i32 {
        std::hint::black_box(value) + 1
    }

    unsafe extern "system" fn counting_hook(value: i32) -> i32 {
        CALLED.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the trampoline holds the relocated prologue of `add_one`.
        let original: unsafe extern "system" fn(i32) -> i32 =
            unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
        unsafe { original(value) * 10 }
    }

    #[test]
    fn a_hook_forwards_to_the_trampoline_and_restores() {
        let target = add_one as *const () as *mut u8;
        // SAFETY: both functions share the `i32 -> i32` signature.
        let mut detour =
            unsafe { Detour::install(target, counting_hook as *const u8) }.expect("install");
        ORIGINAL.store(detour.original() as usize, Ordering::Release);
        // SAFETY: the patched function keeps its signature.
        let patched: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(target) };
        assert_eq!(unsafe { patched(1) }, 20);
        assert_eq!(CALLED.load(Ordering::Relaxed), 1);
        // SAFETY: nothing is executing inside the detour here.
        unsafe { detour.remove() }.expect("remove");
        assert_eq!(unsafe { add_one(1) }, 2);
    }

    #[test]
    fn the_probe_function_is_decodable() {
        let target = add_one as *const () as *mut u8;
        // SAFETY: reading the first bytes of a live function in this process.
        let bytes = unsafe { std::slice::from_raw_parts(target, 28) };
        println!("add_one: {:02X?}", bytes);
        assert!(decode::span(bytes, PATCH_LEN).is_some(), "prologue decodes");
    }

    #[test]
    fn a_null_target_is_refused() {
        // SAFETY: the null check happens before any dereference.
        let result = unsafe { Detour::install(std::ptr::null_mut(), counting_hook as *const u8) };
        assert_eq!(result.err(), Some(DetourError::Decode));
    }
}
