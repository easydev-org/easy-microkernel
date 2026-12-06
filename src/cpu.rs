//! CPU helpers: interrupt enable/disable and RFLAGS inspection.

use core::arch::asm;

#[inline]
pub fn enable_interrupts() {
    unsafe { asm!("sti", options(nomem, nostack)) }
}

#[inline]
pub fn disable_interrupts() {
    unsafe { asm!("cli", options(nomem, nostack)) }
}

#[inline]
pub fn interrupts_enabled() -> bool {
    let f: u64;
    unsafe { asm!("pushfq; pop {}", out(reg) f, options(nomem, nostack)) };
    f & (1 << 9) != 0
}

/// This CPU's local APIC id (via CPUID leaf 1, EBX[31:24]).
#[inline]
pub fn lapic_id() -> u8 {
    // CPUID clobbers RBX which LLVM reserves; do it in a tiny asm block that
    // saves/restores rbx explicitly and returns EBX in a GPR we control.
    let id: u32;
    unsafe {
        asm!(
            "mov {tmp:r}, rbx",
            "cpuid",
            "mov {out:e}, ebx",
            "mov rbx, {tmp:r}",
            tmp = out(reg) _,
            out = out(reg) id,
            inout("eax") 1u32 => _,
            inout("ecx") 0u32 => _,
            out("edx") _,
            options(nostack),
        );
    }
    ((id >> 24) & 0xff) as u8
}
