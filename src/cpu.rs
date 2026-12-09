//! CPU helpers: interrupt enable/disable and RFLAGS inspection.

use core::arch::asm;
use core::sync::atomic::Ordering;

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

/// Enable the FPU/SSE for kernel and user mode: CR0.MP=1, CR0.NE=1 (native #MF),
/// CR0.EM=0, CR0.TS=0, CR4.OSFXSR=1, CR4.OSXMMEXCPT=1. Required before any
/// `fxsave`/`fxrstor` (per-task FPU context) or SSE instruction. Safe to call on
/// every CPU (BSP at boot, each AP in setup).
#[inline]
pub fn enable_fpu() {
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        cr0 &= !(1 << 2);  // EM = 0 (no x87 emulation, use real FPU)
        cr0 &= !(1 << 3);  // TS = 0 (no lazy switch)
        cr0 |= 1 << 1;     // MP = 1 (monitor coprocessor)
        cr0 |= 1 << 5;     // NE = 1 (native FPU errors via #MF)
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack));
        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        cr4 |= 1 << 9;     // OSFXSR: enable FXSAVE/FXRSTOR + SSE in user mode
        cr4 |= 1 << 10;    // OSXMMEXCPT: enable SSE exceptions
        // PGE: global pages — kernel (identity map + LAPIC) TLB entries survive
        // a CR3 reload. Gated on CPUID (all x86-64 have it; has_pge used for log).
        cr4 |= 1 << 7;
        // PCIDE (bit 17): enable PCID tagging so each task's user TLB entries can
        // survive a CR3 write (CR3.NOFLUSH). Requires CR4.PGE=1 (set above) and
        // CPUID.1:ECX[17]. Without this a CR3 write flushes the whole TLB and a
        // switch re-walks every user page — the dominant per-switch cost we
        // measured (seL4, which uses PCID, writes CR3 for free: 690 vs 690).
        if has_pcid() {
            cr4 |= 1 << 17;
        }
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack));
        // Cache capability results so hot paths never run CPUID (a VM-exit under
        // KVM). PCID is on iff we set CR4.PCIDE above.
        PCID_ENABLED.store(has_pcid(), Ordering::Relaxed);
        INVPCID_ENABLED.store(has_invpcid(), Ordering::Relaxed);
    }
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

/// True if the CPU supports PGE (CR4.PGE, global pages): CPUID.1:EDX[13].
#[inline]
pub fn has_pge() -> bool {
    let edx: u32;
    unsafe {
        asm!(
            "push rbx",
            "cpuid",
            "pop rbx",
            inout("eax") 1u32 => _,
            inout("ecx") 0u32 => _,
            out("edx") edx,
        );
    }
    edx & (1 << 13) != 0
}

/// True if the CPU supports PCID (CR4.PCIDE): CPUID.1:ECX[17].
#[inline]
pub fn has_pcid() -> bool {
    let ecx: u32;
    unsafe {
        asm!(
            "push rbx",
            "cpuid",
            "pop rbx",
            inout("eax") 1u32 => _,
            out("ecx") ecx,
            out("edx") _,
        );
    }
    ecx & (1 << 17) != 0
}

/// Cached result of PCID enablement (set once in `enable_fpu`). Hot paths read
/// this instead of executing CPUID, which is a VM-exit under virtualisation
/// (~1000s of cycles — fatal if paid on every context switch).
pub static PCID_ENABLED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Cached result of INVPCID support (set once in `enable_fpu`).
pub static INVPCID_ENABLED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// True if the CPU supports INVPCID: CPUID.7.0:EBX[10].
#[inline]
pub fn has_invpcid() -> bool {
    let mut out: u32 = 0;
    unsafe {
        asm!(
            "push rbx",
            "cpuid",
            "mov [{p}], ebx",
            "pop rbx",
            p = in(reg) &mut out as *mut u32,
            inout("eax") 7u32 => _, inout("ecx") 0u32 => _,
            out("edx") _,
        );
    }
    out & (1 << 10) != 0
}

/// CPU vendor + family/model/stepping (CPUID leaf 0 and 1), for identifying the
/// exact CPU model in logs (needed to reproduce CPU-specific bugs on a fixed
/// QEMU model). Returns (vendor[12 bytes packed as u32x3], eax_signature).
pub fn cpu_identity() -> ([u8; 12], u32) {
    let mut vb = [0u8; 12];
    let mut sig: u32 = 0;
    unsafe {
        // Leaf 0: max leaf in EAX, vendor string in EBX, EDX, ECX.
        asm!(
            "cpuid",
            "mov [{p0}], ebx",
            "mov [{p1}], edx",
            "mov [{p2}], ecx",
            p0 = in(reg) &mut vb[0] as *mut u8,
            p1 = in(reg) &mut vb[4] as *mut u8,
            p2 = in(reg) &mut vb[8] as *mut u8,
            inout("eax") 0u32 => _,
            out("edx") _, out("ecx") _,
        );
        // Leaf 1: EAX has family/model/stepping.
        asm!(
            "push rbx",
            "cpuid",
            "pop rbx",
            inout("eax") 1u32 => sig,
            inout("ecx") 0u32 => _,
            out("edx") _,
        );
    }
    (vb, sig)
}
