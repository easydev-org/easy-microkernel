//! Intel VMX mechanism (Stage 1b) — the *only* virtualization code that must run
//! in ring 0. All policy (what goes in the VMCS, the guest image, exit handling,
//! device models) lives in a userland VMM server that drives these primitives.
//!
//! Kernel surface (pure mechanism, hardware-forced to ring 0):
//!   - `Vcpu` object: VMCS page + VMXON page + IO bitmap + MSR bitmap + host stack.
//!   - `create()`     : VMXON, VMCLEAR+VMPTRLD, install FIXED host return state.
//!   - `vmwrite_field`/`vmread_field` : raw VMCS field access (VMM decides fields).
//!   - `run()`        : VMLAUNCH/VMRESUME + exit trampoline; returns exit reason.
//!
//! The kernel never decides guest state or exit policy — it performs the
//! privileged VT-x instructions and reports the raw exit reason back.

use core::arch::asm;

const IA32_FEATURE_CONTROL: u32 = 0x3a;
const IA32_VMX_BASIC: u32 = 0x480;

// VMCS field encodings (Intel SDM 64-bit subset).
pub const VMCS_GUEST_ES_SEL: u32 = 0x0800;
pub const VMCS_GUEST_CS_SEL: u32 = 0x0802;
pub const VMCS_GUEST_SS_SEL: u32 = 0x0804;
pub const VMCS_GUEST_DS_SEL: u32 = 0x0806;
pub const VMCS_GUEST_FS_SEL: u32 = 0x0808;
pub const VMCS_GUEST_GS_SEL: u32 = 0x080a;
pub const VMCS_GUEST_TR_SEL: u32 = 0x080e;
pub const VMCS_HOST_ES_SEL: u32 = 0x0c00;
pub const VMCS_HOST_CS_SEL: u32 = 0x0c02;
pub const VMCS_HOST_SS_SEL: u32 = 0x0c04;
pub const VMCS_HOST_DS_SEL: u32 = 0x0c06;
pub const VMCS_HOST_FS_SEL: u32 = 0x0c08;
pub const VMCS_HOST_GS_SEL: u32 = 0x0c0a;
pub const VMCS_HOST_TR_SEL: u32 = 0x0c0c;
pub const VMCS_CTL_IOA: u32 = 0x2000;
pub const VMCS_CTL_IOB: u32 = 0x2002;
pub const VMCS_CTL_MSR: u32 = 0x2004;
pub const VMCS_CTL_EPT_PTR: u32 = 0x201a;
pub const VMCS_CTL_PIN: u32 = 0x4000;
pub const VMCS_CTL_PRIMARY: u32 = 0x4002;
pub const VMCS_CTL_EXCEPTION_BITMAP: u32 = 0x4004;
pub const VMCS_CTL_EXIT: u32 = 0x400c;
pub const VMCS_CTL_ENTRY: u32 = 0x4012;
pub const VMCS_CTL_ENTRY_INT_INFO: u32 = 0x4016;
pub const VMCS_CTL_SECONDARY: u32 = 0x401e;
pub const VMCS_EXIT_REASON: u32 = 0x4402;
pub const VMCS_EXIT_QUAL: u32 = 0x6400;
pub const VMCS_EXIT_INTR_INFO: u32 = 0x4404;
pub const VMCS_EXIT_INSTR_LEN: u32 = 0x440c;
pub const VMCS_GUEST_CR0: u32 = 0x6800;
pub const VMCS_GUEST_CR3: u32 = 0x6802;
pub const VMCS_GUEST_CR4: u32 = 0x6804;
pub const VMCS_GUEST_ES_BASE: u32 = 0x6806;
pub const VMCS_GUEST_CS_BASE: u32 = 0x6808;
pub const VMCS_GUEST_SS_BASE: u32 = 0x680a;
pub const VMCS_GUEST_DS_BASE: u32 = 0x680c;
pub const VMCS_GUEST_FS_BASE: u32 = 0x680e;
pub const VMCS_GUEST_GS_BASE: u32 = 0x6810;
pub const VMCS_GUEST_TR_BASE: u32 = 0x6814;
pub const VMCS_GUEST_GDTR_BASE: u32 = 0x6816;
pub const VMCS_GUEST_IDTR_BASE: u32 = 0x6818;
pub const VMCS_GUEST_RSP: u32 = 0x681c;
pub const VMCS_GUEST_RIP: u32 = 0x681e;
pub const VMCS_GUEST_RFLAGS: u32 = 0x6820;
pub const VMCS_CTL_CR0_MASK: u32 = 0x6000;
pub const VMCS_CTL_CR4_MASK: u32 = 0x6002;
pub const VMCS_CTL_CR0_SHADOW: u32 = 0x6004;
pub const VMCS_GUEST_ES_LIMIT: u32 = 0x4800;
pub const VMCS_GUEST_CS_LIMIT: u32 = 0x4802;
pub const VMCS_GUEST_SS_LIMIT: u32 = 0x4804;
pub const VMCS_GUEST_DS_LIMIT: u32 = 0x4806;
pub const VMCS_GUEST_FS_LIMIT: u32 = 0x4808;
pub const VMCS_GUEST_GS_LIMIT: u32 = 0x480a;
pub const VMCS_GUEST_TR_LIMIT: u32 = 0x480e;
pub const VMCS_GUEST_GDTR_LIMIT: u32 = 0x4810;
pub const VMCS_GUEST_IDTR_LIMIT: u32 = 0x4812;
pub const VMCS_GUEST_ES_AR: u32 = 0x4814;
pub const VMCS_GUEST_CS_AR: u32 = 0x4816;
pub const VMCS_GUEST_SS_AR: u32 = 0x4818;
pub const VMCS_GUEST_DS_AR: u32 = 0x481a;
pub const VMCS_GUEST_FS_AR: u32 = 0x481c;
pub const VMCS_GUEST_GS_AR: u32 = 0x481e;
pub const VMCS_GUEST_TR_AR: u32 = 0x4822;
pub const VMCS_GUEST_INTERRUPTABILITY: u32 = 0x4824;
pub const VMCS_GUEST_ACTIVITY: u32 = 0x4826;
pub const VMCS_HOST_CR0: u32 = 0x6c00;
pub const VMCS_HOST_CR3: u32 = 0x6c02;
pub const VMCS_HOST_CR4: u32 = 0x6c04;
pub const VMCS_HOST_EFER: u32 = 0x2c02;
pub const IA32_EFER: u32 = 0xc000_0080;
pub const VMCS_HOST_FS_BASE: u32 = 0x6c06;
pub const VMCS_HOST_GS_BASE: u32 = 0x6c08;
pub const VMCS_HOST_TR_BASE: u32 = 0x6c0a;
pub const VMCS_HOST_GDTR_BASE: u32 = 0x6c0c;
pub const VMCS_HOST_IDTR_BASE: u32 = 0x6c0e;
pub const VMCS_HOST_RSP: u32 = 0x6c14;
pub const VMCS_HOST_RIP: u32 = 0x6c16;

pub const HOST_STACK_SIZE: usize = 8192;

/// Per-Vcpu kernel-side state. **repr(C)** with explicit ordering so the exit
/// trampoline can address fields by fixed offset. Offsets used by asm:
///   +0  last_exit_reason (u64)
///   +8  last_exit_qual   (u64)
///   +16 launched         (u64, 0/1)
#[repr(C)]
pub struct Vcpu {
    pub last_exit_reason: u64,
    pub last_exit_qual: u64,
    pub launched: u64,
    pub marker: u64,
    pub guest_rax: u64, // guest RAX captured at VM-exit (for PIO data)
    pub vmcs_pa: u64,
    pub host_cr3: u64,
    pub vmcs_rev: u32,
    pub _pad: u32,
    pub io_bitmap_pa: u64,
    pub msr_bitmap_pa: u64,
    pub host_stack_pa: u64,
    pub live: u64,
    pub guest_esi: u64, // value loaded into guest RSI at VMLAUNCH (Linux boot_params ptr)
    pub guest_rbx: u64,
    pub guest_rcx: u64,
    pub guest_rdx: u64,
    pub guest_rsi: u64,
    pub guest_rdi: u64,
    pub guest_rbp: u64,
}

const MAX_VCPU: usize = 16;
static mut VCPUS: [Vcpu; MAX_VCPU] = [const {
    Vcpu { last_exit_reason: 0, last_exit_qual: 0, launched: 0, marker: 0, guest_rax: 0, vmcs_pa: 0, host_cr3: 0, vmcs_rev: 0, _pad: 0, io_bitmap_pa: 0, msr_bitmap_pa: 0, host_stack_pa: 0, live: 0, guest_esi: 0, guest_rbx: 0, guest_rcx: 0, guest_rdx: 0, guest_rsi: 0, guest_rdi: 0, guest_rbp: 0 }
}; MAX_VCPU];

fn cpuid_vmx() -> bool {
    let ecx: u32;
    unsafe {
        asm!("push rbx", "cpuid", "pop rbx", inout("eax") 1u32 => _, inout("ecx") 0u32 => ecx, out("edx") _);
    }
    ecx & (1 << 5) != 0
}
fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack)); }
    ((hi as u64) << 32) | lo as u64
}
fn wrmsr(msr: u32, val: u64) {
    unsafe { asm!("wrmsr", in("ecx") msr, in("eax") val as u32, in("edx") (val >> 32) as u32, options(nomem, nostack)); }
}
fn read_cr0() -> u64 { let v: u64; unsafe { asm!("mov {}, cr0", out(reg) v, options(nostack)) }; v }
fn read_cr4() -> u64 { let v: u64; unsafe { asm!("mov {}, cr4", out(reg) v, options(nostack)) }; v }
fn write_cr4(v: u64) { unsafe { asm!("mov cr4, {}", in(reg) v, options(nostack)) }; }
fn vmread(field: u32) -> u64 {
    let v: u64;
    unsafe { asm!("vmread {0}, {1}", out(reg) v, in(reg) field as u64, options(nostack)); }
    v
}
fn vmwrite(field: u32, val: u64) {
    unsafe { asm!("vmwrite {0}, {1}", in(reg) field as u64, in(reg) val, options(nostack)); }
}

/// Read a VMX capability MSR (IA32_VMX_*). Ring-0-only read; exposed to the
/// userland VMM so it can choose valid execution-control bits itself.
pub fn cap_msr(msr: u32) -> u64 {
    rdmsr(msr)
}

/// Leave VMX root operation on the current core (VMXOFF). Safe to call if not in
/// VMX operation. Used after a one-shot guest run so scheduling/idle is unaffected.
pub fn vmxoff_core() {
    unsafe { asm!("vmxoff", options(nostack, preserves_flags)); }
    // Also clear CR4.VMXE so this core is fully out of VMX mode.
    write_cr4(read_cr4() & !(1u64 << 13));
}

/// Activate VMX root operation on this core (idempotent). Returns the VMCS
/// revision id, or None if VT-x is unavailable.
fn vmxon_core() -> Option<u32> {
    if !cpuid_vmx() { return None; }
    let mut fc = rdmsr(IA32_FEATURE_CONTROL);
    if fc & 1 == 0 {
        fc |= (1 << 2) | 1;
        wrmsr(IA32_FEATURE_CONTROL, fc);
    } else if fc & (1 << 2) == 0 {
        return None;
    }
    let revision = (rdmsr(IA32_VMX_BASIC) & 0x7fff_ffff) as u32;
    write_cr4(read_cr4() | (1 << 13));
    let region = crate::pmm::alloc_frame()?;
    let p = region as *mut u8;
    unsafe { core::ptr::write_bytes(p, 0, 4096); core::ptr::write_unaligned(p as *mut u32, revision); }
    let region_pa = region;
    let err: u8;
    unsafe { asm!("vmxon [{r}]", "setna {e}", r = in(reg) &region_pa, e = out(reg_byte) err, options(nostack)); }
    if err != 0 { return None; }
    crate::serial::write_str("[vmm] vmxon_pa=");
    crate::serial::write_hex(region_pa);
    crate::serial::write_str("\n");
    Some(revision)
}

/// Create a Vcpu object; returns a stable handle (side-table index) or None.
pub fn create() -> Option<u64> {
    crate::serial::write_str("[vmm] create: vmxon_core\n");
    let rev = vmxon_core()?;
    crate::serial::write_str("[vmm] create: alloc pages\n");
    let vmcs_pa = crate::pmm::alloc_frame()?;
    unsafe { core::ptr::write_bytes(vmcs_pa as *mut u8, 0, 4096); core::ptr::write_unaligned(vmcs_pa as *mut u32, rev); }
    let io_pa = crate::pmm::alloc_contiguous(2)?;
    let msr_pa = crate::pmm::alloc_frame()?;
    let host_stack_pa = crate::pmm::alloc_contiguous(HOST_STACK_SIZE / 4096)?;
    unsafe {
        core::ptr::write_bytes(io_pa as *mut u8, 0xff, 8192);
        core::ptr::write_bytes(msr_pa as *mut u8, 0xff, 4096);
    }
    crate::serial::write_str("[vmm] create: vmclear\n");
    let vpa = vmcs_pa;
    let err: u8;
    unsafe {
        asm!("vmclear [{r}]", r = in(reg) &vpa, options(nostack));
    }
    crate::serial::write_str("[vmm] create: vmptrld\n");
    unsafe {
        asm!("vmptrld [{r}]", "setna {e}", r = in(reg) &vpa, e = out(reg_byte) err, options(nostack));
    }
    if err != 0 { return None; }
    crate::serial::write_str("[vmm] create: host state vmcs_pa=");
    crate::serial::write_hex(vmcs_pa);
    // Confirm the VMCS is current + readable: a fresh VMCS reads fields as 0.
    crate::serial::write_str(" postvmptrld_reason=");
    crate::serial::write_hex(vmread(VMCS_EXIT_REASON));
    crate::serial::write_str("\n");

    // FIXED host return state (where the kernel resumes on VM-exit).
    vmwrite(VMCS_HOST_CR0, read_cr0());
    vmwrite(VMCS_HOST_CR3, crate::paging::read_cr3());
    vmwrite(VMCS_HOST_CR4, read_cr4());
    // HOST_EFER is required when exit controls "load host IA32_EFER" is set.
    vmwrite(VMCS_HOST_EFER, rdmsr(IA32_EFER));
    // HOST_FS/GS_BASE: on VM-exit hardware loads these. easyos keeps per-CPU state
    // (this_cpu/cur_tid) in the GS base, so HOST_GS_BASE MUST be the current core's
    // GS base — setting it to 0 corrupts per-CPU state after every VM-exit (which
    // manifested as the VMM task becoming 'task 0' and the scheduler stalling).
    const IA32_GS_BASE: u32 = 0xc000_0101;
    const IA32_FS_BASE: u32 = 0xc000_0100;
    vmwrite(VMCS_HOST_GS_BASE, rdmsr(IA32_GS_BASE));
    vmwrite(VMCS_HOST_FS_BASE, rdmsr(IA32_FS_BASE));
    let (tr_base, tr_sel) = crate::gdt::tss_base_sel();
    vmwrite(VMCS_HOST_TR_BASE, tr_base);
    vmwrite(VMCS_HOST_TR_SEL, tr_sel as u64);
    vmwrite(VMCS_HOST_CS_SEL, crate::gdt::KCODE as u64);
    vmwrite(VMCS_HOST_SS_SEL, crate::gdt::KDATA as u64);
    vmwrite(VMCS_HOST_DS_SEL, crate::gdt::KDATA as u64);
    vmwrite(VMCS_HOST_ES_SEL, crate::gdt::KDATA as u64);
    vmwrite(VMCS_HOST_FS_SEL, 0);
    vmwrite(VMCS_HOST_GS_SEL, 0);
    let (gdt_base, _gdt_limit) = read_dtr(true);
    let (idt_base, _idt_limit) = read_dtr(false);
    vmwrite(VMCS_HOST_GDTR_BASE, gdt_base);
    vmwrite(VMCS_HOST_IDTR_BASE, idt_base);
    extern "C" { fn vmx_exit_trampoline(); }
    vmwrite(VMCS_HOST_RSP, host_stack_pa + HOST_STACK_SIZE as u64);
    vmwrite(VMCS_HOST_RIP, vmx_exit_trampoline as u64);
    vmwrite(VMCS_CTL_IOA, io_pa);
    vmwrite(VMCS_CTL_IOB, io_pa + 4096);
    vmwrite(VMCS_CTL_MSR, msr_pa);
    crate::serial::write_str("[vmm] create: done\n");

    for i in 0..MAX_VCPU {
        unsafe {
            if VCPUS[i].live == 0 {
                VCPUS[i] = Vcpu {
                    last_exit_reason: 0, last_exit_qual: 0, launched: 0, marker: 0, guest_rax: 0, vmcs_pa,
                    host_cr3: crate::paging::read_cr3(),
                    vmcs_rev: rev, _pad: 0, io_bitmap_pa: io_pa, msr_bitmap_pa: msr_pa,
                    host_stack_pa, live: 1, guest_esi: 0, guest_rbx: 0, guest_rcx: 0, guest_rdx: 0, guest_rsi: 0, guest_rdi: 0, guest_rbp: 0,
                };
                return Some(i as u64);
            }
        }
    }
    None
}

fn vcpu(id: u64) -> Option<&'static mut Vcpu> {
    let i = id as usize;
    if i >= MAX_VCPU { return None; }
    unsafe { if VCPUS[i].live != 0 { Some(&mut VCPUS[i]) } else { None } }
}

fn read_dtr(gdt: bool) -> (u64, u64) {
    #[repr(C, packed)] struct D { limit: u16, base: u64 }
    let mut d = D { limit: 0, base: 0 };
    unsafe {
        if gdt { asm!("sgdt [{0}]", in(reg) &mut d, options(nostack)); }
        else { asm!("sidt [{0}]", in(reg) &mut d, options(nostack)); }
    }
    ({ d.base }, { d.limit } as u64)
}

fn load_vmcs(v: &Vcpu) -> bool {
    let pa = v.vmcs_pa;
    let err: u8;
    unsafe { asm!("vmptrld [{r}]", "setna {e}", r = in(reg) &pa, e = out(reg_byte) err, options(nostack)); }
    err == 0
}

pub fn vmwrite_field(id: u64, field: u32, val: u64) -> bool {
    match vcpu(id) {
        Some(v) => { if !load_vmcs(v) { return false; } vmwrite(field, val); true }
        None => false,
    }
}
pub fn vmread_field(id: u64, field: u32) -> Option<u64> {
    match vcpu(id) {
        Some(v) => { if !load_vmcs(v) { return None; } Some(vmread(field)) }
        None => None,
    }
}
pub fn exit_reason(id: u64) -> Option<u64> { vcpu(id).map(|v| v.last_exit_reason) }
pub fn exit_qual(id: u64) -> Option<u64> { vcpu(id).map(|v| v.last_exit_qual) }
pub fn host_cr3(id: u64) -> Option<u64> { vcpu(id).map(|v| v.host_cr3) }
pub fn guest_rax(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rax) }
pub fn guest_rbx(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rbx) }
pub fn guest_rcx(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rcx) }
pub fn guest_rdx(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rdx) }
pub fn guest_rsi(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rsi) }
pub fn guest_rdi(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rdi) }
pub fn guest_rbp(id: u64) -> Option<u64> { vcpu(id).map(|v| v.guest_rbp) }
/// Read the live VMCS EXIT_QUALIFICATION (0x6400) — for IO exits this encodes the
/// port, direction, size. Re-vmptrlds the VMCS first so it's the current one.
pub fn io_qual(id: u64) -> Option<u64> {
    // EXIT_QUALIFICATION captured by the exit trampoline (VMCS guaranteed current
    // there); for IO exits it encodes direction (bit0) and port (bits 31:16).
    vcpu(id).map(|v| v.last_exit_qual)
}
pub fn set_launched(id: u64, launched: bool) {
    if let Some(v) = vcpu(id) { v.launched = launched as u64; }
}
/// Set the value loaded into the guest RSI at VMLAUNCH (for Linux boot_params ptr).
pub fn set_guest_esi(id: u64, esi: u64) {
    if let Some(v) = vcpu(id) { v.guest_esi = esi; }
}

extern "C" { fn vmx_enter(vcpu: *mut Vcpu) -> u64; }

/// Run the guest. Returns the VM-exit reason (low 16 bits). Qualification is
/// stored in the Vcpu for `exit_qual`. The VMM has already set every VMCS field.
pub fn run(id: u64) -> Option<u64> {
    let v = vcpu(id)?;
    if !load_vmcs(v) { return None; }
    let was_launched = v.launched != 0;
    let r = unsafe { vmx_enter(v as *mut Vcpu) };
    // On a successful entry that VM-exited (r != -1), the VMCS launch-state must
    // be recorded as "launched" in the VMCS memory (offset 8). Real hardware sets
    // it on VMLAUNCH, but under nested KVM the launch is emulated — so when we
    // later VMPTRLD the VMCS again, KVM reads launch_state from memory. Write 1 so a
    // subsequent VMRESUME passes nested_vmx_run's launch_state check.
    if r != u64::MAX && !was_launched {
        unsafe { core::ptr::write_unaligned((v.vmcs_pa + 8) as *mut u32, 1); }
    }
    // CPUID emulation: when L2 executed CPUID, the exit happened BEFORE it ran, so
    // guest_rax/guest_rcx hold the leaf/subleaf. Run CPUID on the host with those
    // inputs and write EAX/EBX/ECX/EDX results back into the Vcpu; the next
    // vmx_enter loads them into the guest registers so L2 sees real results.
    if (v.last_exit_reason & 0xffff) == 10 {
        let leaf = v.guest_rax as u32;
        let sub = v.guest_rcx as u32;
        let (a, b, c, d): (u32, u32, u32, u32);
        unsafe {
            core::arch::asm!(
                "push rbx", "cpuid", "mov {ebx:e}, ebx", "pop rbx",
                inout("eax") leaf => a,
                inout("ecx") sub => c,
                ebx = out(reg) b,
                out("edx") d,
            );
        }
        v.guest_rax = a as u64;
        v.guest_rbx = b as u64;
        v.guest_rcx = c as u64;
        v.guest_rdx = d as u64;
        // Advance GUEST_RIP past the 2-byte CPUID (0F A2); KVM exits before it runs.
        let rip = vmread(VMCS_GUEST_RIP);
        let ilen = { let l = vmread(0x440c) & 0xf; if l == 0 { 2 } else { l } };
        vmwrite(VMCS_GUEST_RIP, rip + ilen);
    }
    // MSR read (31) / write (32): ECX = MSR index; value in EAX:EDX.
    let rr = v.last_exit_reason & 0xffff;
    if rr == 31 || rr == 32 {
        let msr = v.guest_rcx as u32;
        if rr == 31 {
            let val = rdmsr(msr);
            v.guest_rax = (val & 0xffff_ffff) as u64;
            v.guest_rdx = (val >> 32) as u64;
        } else {
            let val = (v.guest_rax & 0xffff_ffff) | ((v.guest_rdx & 0xffff_ffff) << 32);
            wrmsr(msr, val);
        }
        let rip = vmread(VMCS_GUEST_RIP);
        let ilen = { let l = vmread(0x440c) & 0xf; if l == 0 { 2 } else { l } };
        vmwrite(VMCS_GUEST_RIP, rip + ilen);
    }
    Some(v.last_exit_reason)
}

// Register-save + VMLAUNCH/VMRESUME. The exit trampoline restores the kernel
// stack and callee-saved regs saved here, then returns to vmx_enter's caller.
core::arch::global_asm!(
    r#"
    .text
    .globl vmx_enter
vmx_enter:
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15
    /* Remember where to return (this kernel rsp) and the Vcpu pointer. */
    mov [rip + vmr_save_rsp], rsp
    mov [rip + vmr_vcpu], rdi
    /* launched flag at offset 16. */
    movzx eax, byte ptr [rdi + 16]
    test eax, eax
    jnz 1f
    mov byte ptr [rdi + 16], 1
    mov rsi, [rdi + 96]       /* guest RSI = boot_params ptr (Linux boot protocol) */
    /* Load L2 GPRs from Vcpu so an emulated CPUID's results take effect. */
    mov rax, [rdi + 32]
    mov rbx, [rdi + 104]
    mov rcx, [rdi + 112]
    mov rdx, [rdi + 120]
    vmlaunch
    jmp 2f
1:
    mov rax, [rdi + 32]
    mov rbx, [rdi + 104]
    mov rcx, [rdi + 112]
    mov rdx, [rdi + 120]
    mov rsi, [rdi + 96]
    vmresume
2:
    /* If we reach here the launch/resume FAILED (CF or ZF set). Record the VMCS
       instruction-error field so userland can diagnose (mechanism, not policy). */
    mov byte ptr [rdi + 16], 0
    mov qword ptr [rdi + 24], 0xAA   /* marker: failure path */
    mov rax, 0x4400           /* VMCS_INSTRUCTION_ERROR */
    vmread rcx, rax
    and rcx, 0xffff
    mov [rdi + 8], rcx        /* stash in last_exit_qual for diagnosis */
    mov rax, -1
    jmp 3f

    .globl vmx_exit_trampoline
vmx_exit_trampoline:
    mov rdi, [rip + vmr_vcpu]
    mov qword ptr [rdi + 24], 0xBB   /* marker: exit trampoline */
    /* Capture the guest's RAX (unchanged by VM-exit; holds PIO data byte on an
       OUT exit) before we clobber RAX. */
    mov [rdi + 32], rax
    mov [rdi + 104], rbx
    mov [rdi + 112], rcx
    mov [rdi + 120], rdx
    mov [rdi + 128], rsi
    mov [rdi + 136], rdi
    mov [rdi + 144], rbp
    /* Hardware loaded HOST_RSP/HOST_RIP here on VM-exit. Read the reason and
       restore the kernel stack + registers we saved in vmx_enter. */
    mov rax, 0x4402           /* VMCS_EXIT_REASON */
    vmread rdx, rax
    mov eax, edx
    and eax, 0xffff
    and edx, 0x80000000       /* keep bit31: 'entered with pending exception' */
    or eax, edx
    mov rdi, [rip + vmr_vcpu]
    movzx rdx, ax
    mov [rdi + 0], rdx        /* last_exit_reason (low 16) */
    /* Stash the EXIT_QUALIFICATION (0x6400) into last_exit_qual — for IO exits this
       holds direction/port; for other exits the qualification. */
    mov rax, 0x6400
    vmread rcx, rax
    mov [rdi + 8], rcx
    /* Return value = last_exit_reason, NOT the leftover field-id in rax. */
    movzx rax, dx
    mov rsp, [rip + vmr_save_rsp]
3:
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret

    .bss
    .align 8
vmr_save_rsp: .quad 0
vmr_vcpu:     .quad 0
    "#
);

pub fn probe_revision() -> Option<u32> { vmxon_core() }
