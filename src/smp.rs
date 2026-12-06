//! SMP support with real AP (application processor) bring-up.
//!
//! BSP flow: enumerate CPUs via ACPI (acpi.rs); map + enable the LAPIC; copy the
//! trampoline (trampoline.S) to 0x8000 with the BSP CR3, 64-bit ap_main entry and
//! a stack; then INIT-SIPI-SIPI each AP's LAPIC id. Each AP enters long mode on
//! the BSP page tables and runs ap_main, which counts itself in.

use crate::cpu;
use crate::paging;
use core::sync::atomic::{AtomicUsize, Ordering};

pub const APIC_BASE: u64 = 0xfee0_0000;
const TRAMPOLINE_ADDR: u64 = 0x8000;
const TRAMPOLINE_VEC: u32 = 0x08; // 0x8000 >> 12

// Per-AP stack region: each AP gets 16 KiB, based near 0x9_0000 (identity mapped,
// below 1 MiB). AP stacks grow downward from these tops.
const AP_STACK_BASE: u64 = 0x0009_0000;
const AP_STACK_SIZE: u64 = 0x4000;

pub static AP_COUNT: AtomicUsize = AtomicUsize::new(0);
static AP_ID_BITS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

extern "C" {
    static __trampoline_start: u8;
    static __trampoline_end: u8;
}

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

pub fn map_lapic() {
    let cr3 = paging::read_cr3();
    paging::map_mmio(cr3, APIC_BASE);
}

pub fn enable_lapic() {
    unsafe {
        let mut b = rdmsr(0x1B);
        b = (b & !0xFFFF_F000) | (APIC_BASE & 0xFFFF_F000);
        b |= 1 << 11;
        wrmsr(0x1B, b);
        lapic_wr(0xF0, 0x1FF);
    }
}

pub fn apic_id_from_lapic() -> Option<u8> {
    unsafe { Some(((lapic_rd(0x20) >> 24) & 0xff) as u8) }
}

/// Copy the trampoline to 0x8000 and write its fixed data slots.
fn place_trampoline(cr3: u64, stack_top: u64) {
    unsafe {
        let s = &__trampoline_start as *const u8;
        let e = &__trampoline_end as *const u8;
        let len = e as usize - s as usize;
        let dst = TRAMPOLINE_ADDR as *mut u8;
        core::ptr::copy_nonoverlapping(s, dst, len);
        // fixed slots the trampoline reads (see trampoline.S)
        core::ptr::write_unaligned((TRAMPOLINE_ADDR + 0x81F0 - 0x8000) as *mut u64, cr3);
        core::ptr::write_unaligned((TRAMPOLINE_ADDR + 0x81F8 - 0x8000) as *mut u64, ap_main as usize as u64);
        core::ptr::write_unaligned((TRAMPOLINE_ADDR + 0x81E0 - 0x8000) as *mut u64, stack_top);
    }
}

/// 64-bit AP entry. Counts in (atomic, no serial from APs) and parks with
/// interrupts disabled so it never disturbs the BSP.
#[no_mangle]
pub extern "C" fn ap_main() -> ! {
    crate::cpu::disable_interrupts();
    let id = cpu::lapic_id();
    let bit = 1u32 << (id & 31);
    let prev = AP_ID_BITS.fetch_or(bit, Ordering::SeqCst);
    if prev & bit == 0 {
        AP_COUNT.fetch_add(1, Ordering::SeqCst);
    }
    loop {
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)) }
    }
}

unsafe fn send_ipi(apic_id: u8, cmd: u32) {
    lapic_wr(0x310, (apic_id as u32) << 24); // ICR high: destination
    lapic_wr(0x300, cmd);                    // ICR low: command
    let mut spins = 0u64;
    while lapic_rd(0x300) & (1 << 12) != 0 && spins < 50_000_000 {
        spins += 1;
        core::hint::spin_loop();
    }
}

unsafe fn delay() {
    for _ in 0..5_000_000 { core::hint::spin_loop(); }
}

/// Bring up all APs in `ids` except `bsp_id`. Each AP gets its own stack.
pub fn bring_up(ids: &[u8], bsp_id: u8) -> usize {
    let cr3 = paging::read_cr3();
    let mut sent = 0usize;
    let mut stack_idx = 0u64;
    for &id in ids {
        if id == bsp_id {
            continue;
        }
        // Place a fresh trampoline copy with this AP's stack top.
        let stack_top = AP_STACK_BASE + (stack_idx + 1) * AP_STACK_SIZE;
        place_trampoline(cr3, stack_top);
        stack_idx += 1;
        unsafe {
            send_ipi(id, 0x000C_4500); // INIT assert
            delay();
            send_ipi(id, 0x000C_0500); // INIT deassert
            delay();
            send_ipi(id, 0x000C_4600 | TRAMPOLINE_VEC); // SIPI 1
            delay();
            send_ipi(id, 0x000C_4600 | TRAMPOLINE_VEC); // SIPI 2
            delay();
        }
        sent += 1;
    }
    sent
}
