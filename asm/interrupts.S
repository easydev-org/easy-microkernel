.att_syntax prefix
/* Interrupt/exception stubs (AT&T syntax).
 *
 * Uniform stack layout after isr_common pushes GPRs (low -> high address):
 *   r15 r14 r13 r12 r11 r10 r9 r8 rbp rdi rsi rdx rcx rbx rax  vector  error
 *   rip cs rflags rsp ss
 * This matches `TrapFrame` in src/idt.rs exactly.
 */

    .section .text

    .global isr_page_fault
isr_page_fault:
    pushq $14
    jmp isr_common

    .global isr_gp
isr_gp:
    pushq $13
    jmp isr_common

    .global isr_df
isr_df:
    pushq $8
    jmp isr_common

    .global isr_syscall
isr_syscall:
    pushq $0            /* fake error code */
    pushq $0x80
    jmp isr_common

/* ---- syscall/sysret fastpath (IA32_STAR/LSTAR/FMASK) ----------------------
 * `syscall` does NOT switch stacks: it leaves RSP pointing at the user stack
 * and only sets RCX=return RIP, R11=user RFLAGS, CS/SS=kernel. We must:
 *   1. save the user RSP, load the kernel RSP from gs:[8];
 *   2. build the SAME TrapFrame the int-0x80 path builds, so isr_dispatch is
 *      reused verbatim;
 *   3. return with `sysretq` (RCX->RIP, R11->RFLAGS), restoring user RSP.
 * GS base is permanently the kernel per-CPU area (user never uses GS), so no
 * swapgs is needed. Because `syscall` masks IF via FMASK, the window before we
 * re-enable interrupts is atomic on this core (no timer IRQ mid-entry).
 *
 * Register save order must match TrapFrame (src/idt.rs):
 *   r15 r14 r13 r12 r11 r10 r9 r8 rbp rdi rsi rdx rcx rbx rax vector error
 *   rip cs rflags rsp ss
 * `syscall` clobbers RCX (return RIP) and R11 (user RFLAGS). We stash the user
 * RSP in the per-CPU scratch (gs:[16]) before overwriting RSP.
 */
    .global syscall_entry
syscall_entry:
    /* Save user RSP into GS scratch (gs:[16]) so we can reload it on return. */
    movq %rsp, %gs:16
    /* Switch to the kernel stack for this task/core. */
    movq %gs:8, %rsp
    /* Minimal TrapFrame. We allocate the full 176-byte frame so offsets match the
     * Rust TrapFrame, but we only SAVE/RESTORE the registers that are (a) read by
     * the handler or (b) user-visible and must be preserved across a syscall.
     * Per the syscall ABI, rcx and r11 are clobbered by `syscall` itself, and the
     * callee-saved regs (rbx, rbp, r12-r15) are preserved by the C handler/switch,
     * so none of those need saving. What must be saved+restored: rax(return),
     * rdi,rsi,rdx,r8,r9,r10 (user-visible args the C handler clobbers). */
    subq $176, %rsp
    movq %rax, 112(%rsp)        /* rax = syscall number / return value */
    movq %rdi, 72(%rsp)
    movq %rsi, 80(%rsp)
    movq %rdx, 88(%rsp)
    movq %r8,  56(%rsp)
    movq %r9,  48(%rsp)
    movq %r10, 40(%rsp)
    movq $0x80, 120(%rsp)       /* vector = syscall */
    movq %rcx, 136(%rsp)        /* rip   (syscall saved return RIP) */
    movq %r11, 152(%rsp)        /* rflags */
    movq %gs:16, %rax
    movq %rax, 160(%rsp)        /* rsp   (user stack) */
    /* error(128)/cs(144)/ss(168) are NOT stored: the syscall handler never reads
     * them and sysretq builds CS/SS from STAR. Leaves fewer stores on the hot path. */
    movq %rsp, %rdi             /* arg0 = *mut TrapFrame */
    /* Run the syscall non-preemptible (IF stays 0 from FMASK), like seL4's
     * fastpath. No sti/cli around the handler -> 2 fewer instructions and no
     * interrupt-window. Blocking syscalls still work: they switch to the idle
     * loop (which re-enables IF at its top via sti) until a peer wakes them; the
     * eventual sysretq restores user IF from R11. */
    call isr_dispatch
    /* Restore user-visible caller-saved regs + return value, then sysretq. */
    movq 112(%rsp), %rax        /* return value */
    movq 72(%rsp), %rdi
    movq 80(%rsp), %rsi
    movq 88(%rsp), %rdx
    movq 56(%rsp), %r8
    movq 48(%rsp), %r9
    movq 40(%rsp), %r10
    movq 136(%rsp), %rcx        /* user RIP */
    movq 152(%rsp), %r11        /* user RFLAGS */
    movq 160(%rsp), %rsp        /* user RSP (last) */
    sysretq



    .global isr_timer
isr_timer:
    pushq $0            /* fake error code */
    pushq $0x20         /* vector 32 (IRQ0 remapped) */
    jmp isr_common

isr_common:
    pushq %rax
    pushq %rbx
    pushq %rcx
    pushq %rdx
    pushq %rsi
    pushq %rdi
    pushq %rbp
    pushq %r8
    pushq %r9
    pushq %r10
    pushq %r11
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15

    movq %rsp, %rdi     /* arg0 = *mut TrapFrame */
    call isr_dispatch

    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %r11
    popq %r10
    popq %r9
    popq %r8
    popq %rbp
    popq %rdi
    popq %rsi
    popq %rdx
    popq %rcx
    popq %rbx
    popq %rax

    addq $16, %rsp      /* discard vector + error code */
    iretq
