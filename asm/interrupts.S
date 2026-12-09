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
    /* Build a TrapFrame equivalent to isr_common's. We push in reverse order. */
    pushq $0x1b                 /* user SS (UDATA|3)                       */
    pushq %gs:16                /* user RSP (saved above)                  */
    pushq %r11                  /* user RFLAGS (syscall saved it here)     */
    pushq $0x23                 /* user CS (UCODE|3)                       */
    pushq %rcx                  /* user RIP (syscall saved it here)        */
    pushq $0                    /* error                                   */
    pushq $0x80                 /* vector = syscall                        */
    pushq %rax
    pushq %rbx
    pushq %rcx                  /* (RCX here is return RIP; only user GPRs that */
    pushq %rdx                  /*  the handler may read are rax/rbx/rdi/rsi/rdx/r10) */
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
    movq %rsp, %rdi             /* arg0 = *mut TrapFrame */
    sti                         /* interrupts on now (we were masked by FMASK) */
    call isr_dispatch
    cli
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
    popq %rcx                   /* return-RIP slot; popped, not used           */
    popq %rbx
    popq %rax
    addq $16, %rsp              /* discard vector + error                      */
    /* Frame now holds: rip cs rflags rsp ss (user return state). */
    popq %rcx                   /* RCX = user RIP  (sysretq uses RCX)          */
    addq $8, %rsp               /* skip user CS (sysretq forces it)            */
    popq %r11                   /* R11 = user RFLAGS (sysretq uses R11)        */
    popq %rsp                   /* restore user RSP directly                   */
    sysretq



    .global isr_timer
isr_timer:
    pushq $0            /* fake error code */
    pushq $0x20         /* vector 32 (IRQ0 remapped) */
    jmp isr_common

/* #NM (vector 7): device-not-available — first FPU use after a lazy switch.
 * The FPU-save area is deliberately NOT saved here (the task hasn't modified
 * its state yet); we just clear CR0.TS and load the task's saved state. */
    .global isr_nm
isr_nm:
    pushq $0            /* no error code */
    pushq $7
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
