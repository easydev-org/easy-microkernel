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
    // CPUID writes EBX, which LLVM reserves and may hold live values in. Save and
    // restore rbx in the asm text itself and stash the id straight to memory.
    let mut out_id: u32 = 0;
    unsafe {
        asm!(
            "push rbx",
            "cpuid",
            "mov [{p}], ebx",
            "pop rbx",
            p = in(reg) &mut out_id as *mut u32,
            inout("eax") 1u32 => _,
            inout("ecx") 0u32 => _,
            out("edx") _,
        );
    }
    ((out_id >> 24) & 0xff) as u8
}
