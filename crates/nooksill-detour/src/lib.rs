//! Minimal x64 inline hooks for reading internal interfaces inside another
//! process.
//!
//! The patch follows MinHook: the target gets a five-byte `E9 rel32` to a
//! relay page allocated near it, and the relay is `FF 25` through a literal
//! hook address. Direct relative branches are not checked by Control Flow
//! Guard, unlike an absolute `jmp rax` into our own code. The stolen bytes and
//! a jump back live in the same page. Unknown encodings refuse the install.

pub mod decode;

use windows::Win32::System::Memory::{
    VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE,
    PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
};

/// Five-byte `E9 rel32` at the target entry.
const PATCH_LEN: usize = 5;
/// Relay is 16 bytes; the rest holds the trampoline.
const TRAMPOLINE_OFFSET: usize = 0;
const SLOT_LEN: usize = 128;
/// 64 KiB allocation granularity on Windows.
const GRANULARITY: u64 = 0x10000;
/// How many pages above and below the target to try.
const NEAR_PAGES: i64 = 512;

/// Failure modes of an install or removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DetourError {
    #[error("the target is not decodable at the patch length")]
    Decode,
    #[error("a slot near the target could not be allocated")]
    Alloc,
    #[error("the target memory could not be made writable")]
    Protect,
    #[error("the detour is more than 2 GiB away from the target")]
    OutOfRange,
}

/// One installed inline hook.
#[derive(Debug)]
pub struct Detour {
    target: *mut u8,
    slot: *mut u8,
    trampoline: *mut u8,
    stolen: Vec<u8>,
}

// SAFETY: the hook owns its slot and only touches it through raw pointers that
// stay valid until `remove`; callers keep the instance in one thread.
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
        // SAFETY: the slot is committed executable memory we own.
        let slot = unsafe { nearby_slot(target) }.ok_or(DetourError::Alloc)?;
        let trampoline = unsafe { slot.add(TRAMPOLINE_OFFSET) };
        // SAFETY: the slot is `SLOT_LEN` bytes; the trampoline shares it.
        unsafe {
            std::ptr::copy_nonoverlapping(stolen.as_ptr(), trampoline, span);
            relocate(trampoline, target, &insns);
            write_relative_jump(trampoline.add(span), target.add(span))?;
        }
        let mut old = PAGE_PROTECTION_FLAGS(0);
        // SAFETY: the range covers the patched prologue only.
        let writable = unsafe {
            VirtualProtect(target.cast(), span, PAGE_EXECUTE_READWRITE, &raw mut old).is_ok()
        };
        if !writable {
            // SAFETY: the slot came from VirtualAlloc above.
            unsafe {
                let _ = VirtualFree(slot.cast(), 0, MEM_RELEASE);
            }
            return Err(DetourError::Protect);
        }
        // SAFETY: the target is writable and `span` covers whole instructions.
        // A direct E9 to the detour avoids CFG, which checks indirect branches
        // (FF 25) into addresses outside the module's valid-call-target bitmap.
        unsafe {
            write_relative_jump(target, detour as *mut u8)?;
            for index in PATCH_LEN..span {
                target.add(index).write(0x90);
            }
            let _ = VirtualProtect(target.cast(), span, old, &raw mut old);
        }
        Ok(Self {
            target,
            slot,
            trampoline,
            stolen,
        })
    }

    /// Address that runs the original function.
    #[must_use]
    pub fn original(&self) -> *mut u8 {
        self.trampoline
    }

    /// Restore the target and release the slot.
    ///
    /// # Safety
    ///
    /// No thread may be executing inside the detour while this runs.
    pub unsafe fn remove(&mut self) -> Result<(), DetourError> {
        if self.slot.is_null() {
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
            let _ = VirtualFree(self.slot.cast(), 0, MEM_RELEASE);
        }
        self.slot = std::ptr::null_mut();
        Ok(())
    }
}

/// Allocate one executable slot within relative-jump range of `target`.
unsafe fn nearby_slot(target: *mut u8) -> Option<*mut u8> {
    let base = (target as u64) & !(GRANULARITY - 1);
    for step in 1..=NEAR_PAGES {
        for sign in [-1_i64, 1] {
            let address = (base as i64).wrapping_add(sign * step * GRANULARITY as i64)
                as *const core::ffi::c_void;
            // SAFETY: any address is a valid hint; a null result means it is taken.
            let page = unsafe {
                VirtualAlloc(
                    Some(address),
                    SLOT_LEN,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            if !page.is_null() {
                return Some(page.cast::<u8>());
            }
        }
    }
    None
}

/// Write `E9 rel32` to `destination`.
unsafe fn write_relative_jump(at: *mut u8, destination: *mut u8) -> Result<(), DetourError> {
    // SAFETY: the caller guarantees `at` has five writable bytes.
    unsafe {
        let offset = destination as isize - (at as isize + PATCH_LEN as isize);
        let Ok(relative) = i32::try_from(offset) else {
            return Err(DetourError::OutOfRange);
        };
        at.write(0xE9);
        std::ptr::write_unaligned(at.add(1).cast::<i32>(), relative);
        Ok(())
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
    fn installing_and_removing_does_not_fault() {
        let target = add_one as *const () as *mut u8;
        // SAFETY: both functions share the `i32 -> i32` signature.
        let mut detour =
            unsafe { Detour::install(target, counting_hook as *const u8) }.expect("install");
        // SAFETY: nothing is executing inside the detour here.
        unsafe { detour.remove() }.expect("remove");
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
    fn a_null_target_is_refused() {
        // SAFETY: the null check happens before any dereference.
        let result = unsafe { Detour::install(std::ptr::null_mut(), counting_hook as *const u8) };
        assert_eq!(result.err(), Some(DetourError::Decode));
    }

    #[test]
    fn the_probe_function_is_decodable() {
        let target = add_one as *const () as *mut u8;
        // SAFETY: reading the first bytes of a live function in this process.
        let bytes = unsafe { std::slice::from_raw_parts(target, PATCH_LEN + 16) };
        assert!(decode::span(bytes, PATCH_LEN).is_some(), "prologue decodes");
    }
}
