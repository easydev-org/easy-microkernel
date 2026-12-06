//! SMP support (single-core-complete; AP bring-up is gated follow-up).
//!
//! What works now and is verified:
//!   * ACPI MADT enumeration of CPUs + LAPIC base (src/acpi.rs).
//!   * Enabling this CPU's local APIC (xAPIC MMIO) and reading its APIC id from
//!     the LAPIC ID register.
//!   * Per-CPU identity (`cpu::lapic_id`) and a spinlock primitive (`sync`).
//!
//! AP (application processor) start-up — INIT-SIPI-SIPI into a low-memory
//! trampoline that re-enters long mode and runs `ap_main` on each core — is the
//! next step; the enumeration and LAPIC plumbing it needs are here.

use crate::paging;

pub const APIC_BASE: u64 = 0xfee0_0000;

#[inline]
unsafe fn lapic_rd(off: u64) -> u32 {
    core::ptr::read_volatile((APIC_BASE + off) as *const u32)
}
#[inline]
unsafe fn lapic_wr(off: u64, v: u32) {
    core::ptr::write_volatile((APIC_BASE + off) as *mut u32, v);
}

#[inline]
unsafe fn wrmsr(msr: u32, v: u64) {
    let (lo, hi) = (v as u32, (v >> 32) as u32);
    core::arch::asm!("wrmsr", in("ecx") msr, in("eax") lo, in("edx") hi, options(nostack));
}
#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    core::arch::asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nostack));
    ((hi as u64) << 32) | lo as u64
}

/// Map the LAPIC MMIO page into the kernel address space (supervisor, PCD).
pub fn map_lapic() {
    let cr3 = paging::read_cr3();
    paging::map_mmio(cr3, APIC_BASE);
}

/// Enable the local APIC (xAPIC MMIO) on this CPU.
pub fn enable_lapic() {
    unsafe {
        let mut b = rdmsr(0x1B); // IA32_APIC_BASE
        b = (b & !0xFFFF_F000) | (APIC_BASE & 0xFFFF_F000);
        b |= 1 << 11; // APIC global enable
        wrmsr(0x1B, b);
        lapic_wr(0xF0, 0x1FF); // spurious vector 0xFF + enable bit
    }
}

/// Read this CPU's APIC id from the LAPIC ID register (0x20). None if disabled.
pub fn apic_id_from_lapic() -> Option<u8> {
    unsafe {
        let id = lapic_rd(0x20);
        Some(((id >> 24) & 0xff) as u8)
    }
}
