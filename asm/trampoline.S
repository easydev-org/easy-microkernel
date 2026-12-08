.att_syntax prefix
/* Relocatable AP trampoline. Each AP gets its OWN page at
 *   TRAMPOLINE_BASE + (core-1)*0x1000
 * so the BSP never rewrites a page another AP is executing (the old single
 * shared page raced: a late AP could read a half-rewritten GDT copy -> triple
 * fault). The code computes its own physical base from CS<<4 into %ebx and uses
 * base-relative addressing throughout, so one assembled copy works at any page.
 *
 * BSP writes (absolute, per page, before SIPI):
 *   +0x1F0 = CR3,  +0x1F8 = 64-bit entry (ap_main),  +0x1E0 = stack top,
 *   +0x400 = copy of the real kernel GDT (via gdt::copy_gdt_to), its 6-byte
 *            lgdt descriptor at +0x4B0.
 *
 * Layout within the page: code from 0; scratch/GDTs at .org 0x180 (<0x1E0);
 * fixed data slots 0x1E0..0x200; kernel-GDT copy at 0x400.
 */

    .section .trampoline, "a"
    .code16
    .global trampoline_start
trampoline_start:
    cli
    xorw %ax, %ax
    movw %ax, %ds
    movw %cs, %ax
    movw %ax, %ds            /* DS = this page's paragraph (base>>4) */
    xorl %ebx, %ebx
    movw %cs, %bx
    shll $4, %ebx            /* ebx = physical base of this page */

    /* Build a 6-byte lgdt operand (limit + 32-bit physical base) for the local
     * 32-bit GDT and load it. */
    movw $(gdt32_end - gdt32 - 1), %ax
    movw %ax, (lgt32 - trampoline_start)
    movl %ebx, %eax
    addl $(gdt32 - trampoline_start), %eax
    movl %eax, (lgt32 - trampoline_start + 2)
    lgdt (lgt32 - trampoline_start)

    movl %cr0, %eax
    orl $0x1, %eax
    movl %eax, %cr0

    /* Far jump to 32-bit on selector 0x08 (gdt32 code32). */
    movl %ebx, %eax
    addl $(tramp32 - trampoline_start), %eax
    movl %eax, (fp32 - trampoline_start)
    movw $0x08, (fp32 - trampoline_start + 4)
    ljmpl *(fp32 - trampoline_start)

    .code32
tramp32:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss

    movl (0x1F0)(%ebx), %eax     /* CR3 */
    movl %eax, %cr3

    movl %cr4, %eax
    orl $(1 << 5), %eax
    movl %eax, %cr4

    movl $0xC0000080, %ecx
    rdmsr
    orl $(1 << 8), %eax
    wrmsr

    movl %cr0, %eax
    orl $0x80000001, %eax
    movl %eax, %cr0

    /* Load the COPY of the real kernel GDT (its descriptor at base+0x4B0 was
     * written by gdt::copy_gdt_to with the correct physical base) and enter
     * 64-bit on the KERNEL code selector 0x08. CS=0x08 is byte-identical to the
     * permanent GDT's 0x08, so a later lgdt swap keeps CS valid — no CS reload
     * is ever needed. */
    lgdt (0x4B0)(%ebx)
    movl %ebx, %eax
    addl $(tramp64 - trampoline_start), %eax
    movl %eax, (fp64 - trampoline_start)(%ebx)
    movw $0x08, (fp64 - trampoline_start + 4)(%ebx)
    ljmpl *(fp64 - trampoline_start)(%ebx)

    .code64
tramp64:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movq (0x1E0)(%rbx), %rsp
    xorq %rbp, %rbp
    movq (0x1F8)(%rbx), %rax
    call *%rax
1:  cli
    hlt
    jmp 1b

    .org 0x180
lgt32:   .space 6          /* lgdt operand for the 32-bit GDT */
fp32:    .space 6          /* far pointer to tramp32 */
fp64:    .space 6          /* far pointer to tramp64 */
         .align 16
gdt32:
    .quad 0x0000000000000000
    .quad 0x00CF9A000000FFFF   /* 0x08: code32 */
    .quad 0x00CF92000000FFFF   /* 0x10: data32 */
gdt32_end:

    .global trampoline_end
trampoline_end: