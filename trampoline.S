/* AP trampoline, always executed at physical 0x8000. All addresses are written
 * as (0x8000 + label - trampoline_start) so they are link-independent constants
 * (differences of labels in the same section), avoiding high-address relocations.
 *
 * BSP writes (absolute, before SIPI):
 *   0x81F0 = CR3,  0x81F8 = 64-bit entry (ap_main),  0x81E0 = stack top.
 */

    .set TBASE, 0x8000
    .section .trampoline, "a"
    .code16
    .global trampoline_start
trampoline_start:
    cli
    xorw %ax, %ax
    movw %ax, %ds
    lgdt (TBASE + gdt_desc - trampoline_start)

    movl %cr0, %eax
    orl $0x1, %eax
    movl %eax, %cr0
    ljmpl $0x08, $(TBASE + tramp32 - trampoline_start)

    .code32
tramp32:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss

    movl (TBASE + 0x1F0), %eax     /* CR3 */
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

    lgdt (TBASE + gdt64_desc - trampoline_start)
    ljmpl $0x08, $(TBASE + tramp64 - trampoline_start)

    .code64
tramp64:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movq (TBASE + 0x1E0), %rsp
    xorq %rbp, %rbp
    movq (TBASE + 0x1F8), %rax
    call *%rax
1:  cli
    hlt
    jmp 1b

    .align 16
gdt_desc:
    .word gdt_end - gdt - 1
    .long (TBASE + gdt - trampoline_start)
gdt:
    .quad 0x0000000000000000
    .quad 0x00CF9A000000FFFF
    .quad 0x00CF92000000FFFF
gdt_end:

    /* Mini-GDT for the 64-bit transition, entered on selector 0x08. The CPU
     * CACHES CS/DS descriptors across `lgdt`, so aked after ap_main loads the
     * full kernel GDT, the cached 0x08 (code64) / 0x10 (data) descriptors stay
     * valid — no CS reload needed. Descriptor values 0x00209A/0x000092 are the
     * exact ones proven portable for this 32->64 transition. */
    .align 16
gdt64_desc:
    .word gdt64_end - gdt64 - 1
    .long (TBASE + gdt64 - trampoline_start)
gdt64:
    .quad 0x0000000000000000
    .quad 0x00209A0000000000          /* 0x08 code64 (L=1,D=0) */
    .quad 0x0000920000000000          /* 0x10 data */
gdt64_end:

    .global trampoline_end
trampoline_end:
