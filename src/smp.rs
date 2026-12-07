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
// Per-AP kernel stacks live in BSS (guaranteed reserved, not handed to the PMM).
const AP_STACK_SIZE: u64 = 0x4000;
#[repr(C, align(16))]
struct ApStack([u8; AP_STACK_SIZE as usize]);
static mut AP_STACKS: [ApStack; 8] = [const { ApStack([0; AP_STACK_SIZE as usize]) }; 8];

fn ap_stack_top(core: usize) -> u64 {
    unsafe { (&raw const AP_STACKS[core & 7] as u64) + AP_STACK_SIZE }
}

pub const MAX_CPUS: usize = 8;

pub static AP_COUNT: AtomicUsize = AtomicUsize::new(0);
static AP_ID_BITS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static BSP_ID: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
// Core index 0 is the BSP; APs take 1,2,... Distinct-core counters live here.
pub static CORE_WORK: [core::sync::atomic::AtomicU64; MAX_CPUS] = [
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
];
pub static TICKS: [core::sync::atomic::AtomicU64; MAX_CPUS] = [
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
];
pub static AP_STAGE: [core::sync::atomic::AtomicU64; MAX_CPUS] = [
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
    core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0),
];
pub static DIAG_HALT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Gate the BSP sets after `bring_up` completes (trampoline page no longer being
/// rewritten, all APs checked in). APs must not touch shared scheduler state
/// (TASKS) or take the trampoline before this — doing so races the BSP.
pub static AP_GO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn bsp_id() -> u8 { BSP_ID.load(Ordering::Relaxed) }
pub fn lapic_eoi() { unsafe { lapic_wr(0xB0, 0) }; }

/// This CPU's core index (0 = BSP). Derived from the Task Register, which each
/// core loads with its own TSS selector `(5 + 2*core)*8` — reliable on every core
/// (CPUID/LAPIC-id are not consistent here). Falls back to 0 if unmapped.
#[inline]
/// This CPU's core index for the MAIN (BSP) scheduler. The BSP is always core 0.
/// APs never call this in a scheduling path — they carry their core index in a
/// register (passed by the trampoline). Keeping this a constant 0 gives a
/// correct, race-free single-scheduler BSP while APs run their own per-core work
/// loops keyed by that register. (A full per-CPU scheduler would derive this from
/// GS/TR; deferred.)
#[inline(never)]
pub fn this_cpu() -> usize {
    let core: u64;
    unsafe { core::arch::asm!("mov {0}, gs:[0]", out(reg) core, options(nostack, readonly, preserves_flags)) };
    (core as usize) & (MAX_CPUS - 1)
}

pub fn core_work(core: usize) -> u64 {
    CORE_WORK[core & (MAX_CPUS - 1)].load(Ordering::Relaxed)
}

pub fn bump_core_work(core: usize) {
    CORE_WORK[core & (MAX_CPUS - 1)].fetch_add(1, Ordering::Relaxed);
}

pub fn cores_active() -> usize {
    let mut n = 0;
    for i in 0..MAX_CPUS {
        if CORE_WORK[i].load(Ordering::Relaxed) > 0 { n += 1; }
    }
    n
}

/// Program the current CPU's LAPIC timer to fire `vec` periodically. A large
/// divide makes the AP tick (and thus preempt) slowly, so a tight AP scheduling
/// loop still makes forward progress between interrupts.
pub fn enable_lapic_timer(vec: u32) {
    unsafe {
        lapic_wr(0x3E0, 0x3); // divide by 16
        lapic_wr(0x320, (1 << 17) | (vec & 0xff)); // periodic, vector
        lapic_wr(0x380, 5_000_000); // initial count
    }
}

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

/// Send a fixed-IPI wake-up (vector 0x20) to core `core` so a parked AP leaves
/// `hlt` and checks for a handed-off task.
pub fn wake_core(core: usize) {
    let apic = crate::percpu::APIC_OF_CORE[core & (MAX_CPUS - 1)].load(Ordering::Relaxed);
    if apic != 0xff {
        unsafe { send_ipi(apic, 0x000C_4000 | 0x20) };
    }
}

/// Read THIS core's APIC id from its own LAPIC ID register (per-core, reliable
/// on APs too since the LAPIC page is in the shared kernel page tables).
static mut GS_CORE: [u64; MAX_CPUS] = [0, 1, 2, 3, 4, 5, 6, 7];
pub fn set_gs_core(core: usize) {
    let slot = unsafe { (&raw const GS_CORE[core & (MAX_CPUS - 1)] as *const u64) as u64 };
    let (lo, hi) = (slot as u32, (slot >> 32) as u32);
    unsafe {
        core::arch::asm!("mov ax, 0x10", "mov gs, ax", out("ax") _, options(nostack));
        core::arch::asm!("wrmsr", in("ecx") 0xC0000101u32, in("eax") lo, in("edx") hi, options(nostack));
    }
}
#[inline(never)]
pub fn this_cpu_ap() -> usize {
    let core: u64;
    unsafe { core::arch::asm!("mov {0}, gs:[0]", out(reg) core, options(nostack, readonly, preserves_flags)) };
    (core as usize) & (MAX_CPUS - 1)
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

#[no_mangle]
pub extern "C" fn ap_main() -> ! {
    crate::cpu::disable_interrupts();
    // Dedup by the hardware LAPIC ID register (MMIO, per-core, reliable) — a
    // duplicate SIPI re-enters here; CPUID is unreliable on APs and would let a
    // re-entry double-count AP_COUNT and mint phantom core indices.
    let apic = unsafe { ((lapic_rd(0x20) >> 24) & 0xff) as u8 };
    let bit = 1u32 << (apic & 31);
    if AP_ID_BITS.fetch_or(bit, Ordering::SeqCst) & bit != 0 {
        loop { unsafe { core::arch::asm!("hlt", options(nomem, nostack)) } }
    }
    let core = AP_COUNT.fetch_add(1, Ordering::SeqCst) + 1;
    if core >= MAX_CPUS { loop { unsafe { core::arch::asm!("hlt", options(nomem, nostack)) } } }
    // Per-CPU setup (this is where an intermittent #GP is suspected). Record
    // progress in AP_STAGE so the BSP can see exactly which step each AP reached.
    crate::smp::AP_STAGE[core].store(1, Ordering::SeqCst);
    crate::gdt::adopt_kernel_gdt();
    crate::smp::AP_STAGE[core].store(2, Ordering::SeqCst);
    crate::idt::reload();
    crate::smp::AP_STAGE[core].store(3, Ordering::SeqCst);
    set_gs_core(core);
    let stack_top = ap_stack_top(core);
    crate::smp::AP_STAGE[core].store(4, Ordering::SeqCst);
    crate::gdt::reload_for_cpu(core, stack_top); // sets TSS rsp0 + ltr
    crate::smp::AP_STAGE[core].store(5, Ordering::SeqCst);
    crate::percpu::bump_work(core);
    crate::smp::AP_STAGE[core].store(6, Ordering::SeqCst);
    // Park (AP scheduler loop is experimental; see docs). APs execute kernel
    // code during setup and then idle — the durable, stable multi-core behavior.
    loop { unsafe { core::arch::asm!("hlt", options(nomem, nostack)) } }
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
    BSP_ID.store(bsp_id, Ordering::Relaxed);
    let cr3 = paging::read_cr3();
    let mut sent = 0usize;
    let mut stack_idx = 0u64;
    for &id in ids {
        if id == bsp_id {
            continue;
        }
        // There is only ONE trampoline page (0x8000). Place this AP's copy and
        // wait until it has left the trampoline (checked in from ap_main) before
        // the next iteration overwrites it — otherwise a slow AP executes a blob
        // another AP already rewrote (wrong stack / duplicate APIC id).
        let want = (AP_COUNT.load(Ordering::SeqCst) + 1) as usize;
        let stack_top = ap_stack_top((stack_idx + 1) as usize);
        place_trampoline(cr3, stack_top);
        stack_idx += 1;
        unsafe {
            send_ipi(id, 0x000C_4500); // INIT assert
            delay();
            send_ipi(id, 0x000C_0500); // INIT deassert
            delay();
            send_ipi(id, 0x000C_4600 | TRAMPOLINE_VEC); // single SIPI
        }
        // Wait (bounded) for this AP to check in before reusing the trampoline.
        let mut spins = 0u64;
        while AP_COUNT.load(Ordering::SeqCst) < want && spins < 2_000_000 {
            core::hint::spin_loop();
            spins += 1;
        }
        sent += 1;
    }
    sent
}
