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
