//! GDT + TSS for ring-3 transitions.
//!
//! Selectors:
//!   0x08 kernel code   0x10 kernel data
//!   0x18 user data     0x20 user code
//!   0x28 64-bit TSS

use core::arch::asm;

pub const KCODE: u16 = 0x08;
pub const KDATA: u16 = 0x10;
pub const UDATA: u16 = 0x18; // OR with RPL 3 => 0x1b
pub const UCODE: u16 = 0x20; // OR with RPL 3 => 0x23
pub const TSS_SEL: u16 = 0x28;

const TSS_BYTES: usize = 104;

#[repr(C, align(16))]
struct TssBytes([u8; TSS_BYTES]);

static mut TSS: TssBytes = TssBytes([0; TSS_BYTES]);

#[repr(C, align(16))]
struct Gdt([u64; 7]);
static mut GDT: Gdt = Gdt([
    0x0000000000000000, // 0x00 null
    0x00AF_9A00_0000_FFFF, // 0x08 kernel code: P,DPL0,code,L=1,G=1
    0x00CF_9200_0000_FFFF, // 0x10 kernel data: P,DPL0,data,G=1,D=1
    0x00CF_F200_0000_FFFF, // 0x18 user data: P,DPL3,data,G=1,D=1
    0x00AF_FA00_0000_FFFF, // 0x20 user code: P,DPL3,code,L=1,G=1
    0,                   // 0x28 TSS low (filled at init)
    0,                   // 0x30 TSS high
]);

#[repr(C, packed)]
struct GdtPtr {
    limit: u16,
    base: u64,
}

// The kernel stack the CPU switches to on interrupt/exception from ring 3.
#[repr(C, align(16))]
struct KStack([u8; 32768]);
static mut KERNEL_STACK: KStack = KStack([0; 32768]);

#[inline]
pub fn tss_base() -> u64 {
    &raw const TSS as u64
}

/// Set TSS.rsp0 — the kernel stack the CPU switches to on ring3->ring0 traps.
#[inline]
pub fn set_rsp0(top: u64) {
    unsafe { wr_u64(tss_base() + 4, top) }
}

#[inline]
unsafe fn wr_u64(addr: u64, v: u64) {
    core::ptr::write_unaligned(addr as *mut u64, v);
}
#[inline]
unsafe fn wr_u16(addr: u64, v: u16) {
    core::ptr::write_unaligned(addr as *mut u16, v);
}

pub fn init() {
    let tss_base = tss_base();
    let kstack_top = (&raw const KERNEL_STACK as u64) + 32768;

    unsafe {
        // TSS.rsp0 at offset 4, iomap_base at offset 102 = 104 (no bitmap).
        wr_u64(tss_base + 4, kstack_top);
        wr_u16(tss_base + 102, TSS_BYTES as u16);

        // TSS descriptor (16 bytes across GDT[5] and GDT[6]).
        let limit = (TSS_BYTES - 1) as u64;
        let lo = (limit & 0xFFFF)
            | ((tss_base & 0xFFFF) << 16)
            | (((tss_base >> 16) & 0xFF) << 32)
            | (0x89u64 << 40) // P=1, DPL0, type=1001 (64-bit TSS available)
            | (((limit >> 16) & 0xF) << 48)
            | (((tss_base >> 24) & 0xFF) << 56);
        let hi = (tss_base >> 32) & 0xFFFF_FFFF;
        GDT.0[5] = lo;
        GDT.0[6] = hi;

        let ptr = GdtPtr { limit: (core::mem::size_of::<Gdt>() - 1) as u16, base: &raw const GDT as u64 };
        asm!("lgdt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));

        // Reload data segments and load the task register (0x28 = TSS).
        asm!(
            "mov ax, 0x10",
            "mov ds, ax",
            "mov es, ax",
            "mov ss, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ax, 0x28",
            "ltr ax",
            out("ax") _,
            options(nostack, preserves_flags),
        );
    }
}
