/* AP (application processor) bring-up trampoline.
 *
 * Placed at 0x8000 by the BSP before sending SIPI. Starts in 16-bit real mode
 * (the SIPI vector sets CS:IP = vector<<8 : 0). Walks real -> protected -> long
 * mode on the BSP's page tables, then jumps to the 64-bit ap_main.
 *
 * Fixed data the BSP writes into the blob before launch:
 *   [0x1F0] = CR3 (BSP page tables, identity-mapped low memory)
 *   [0x1F8] = 64-bit entry (ap_main)
 *   [0x1E0] = 64-bit stack top
 *
 * The blob lives in section .trampoline; the BSP copies it to 0x8000. */

    .section .trampoline, "a"
    .code16
    .global trampoline_start
trampoline_start:
    cli
    /* Load a temporary GDT (base = trampoline_start + gdt_offset). */
    xorw %ax, %ax
    movw %ax, %ds
    /* lgdt [gdt_desc] where gdt_desc is at a fixed place in the blob */
    lgdt gdt_desc

    /* Enter protected mode: CR0.PE */
    movl %cr0, %eax
    orl $0x1, %eax
    movl %eax, %cr0

    /* Far jump into 32-bit protected mode. */
    ljmpl $0x08, $tramp32

    .code32
tramp32:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss

    /* Load CR3 from [0x1F0] (blob base 0x8000 + 0x1F0 = 0x81F0). */
    movl 0x81F0, %eax
    movl %eax, %cr3

    /* Enable PAE (CR4.PAE). */
    movl %cr4, %eax
    orl $(1 << 5), %eax
    movl %eax, %cr4

    /* EFER.LME */
    movl $0xC0000080, %ecx
    rdmsr
    orl $(1 << 8), %eax
    wrmsr

    /* Enable paging (CR0.PG) + PE. */
    movl %cr0, %eax
    orl $0x80000001, %eax
    movl %eax, %cr0

    /* Reload with a 64-bit GDT and far jump into long mode. */
    lgdt gdt64_desc
    ljmpl $0x18, $tramp64

    .code64
tramp64:
    movw $0x20, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    /* Stack from [0x81E0]. */
    movq 0x81E0, %rsp
    xorq %rbp, %rbp
    /* Jump to ap_main from [0x81F8]. */
    movq 0x81F8, %rax
    call *%rax
1:  cli
    hlt
    jmp 1b

    .align 16
gdt_desc:
    .word gdt_end - gdt - 1
    .long gdt
gdt:
    .quad 0x0000000000000000
    .quad 0x00CF9A000000FFFF   /* 0x08 32-bit code */
    .quad 0x00CF92000000FFFF   /* 0x10 32-bit data */
gdt_end:

    .align 16
gdt64_desc:
    .word gdt64_end - gdt64 - 1
    .long gdt64
gdt64:
    .quad 0x0000000000000000
    .quad 0x0000000000000000
    .quad 0x0000000000000000
    .quad 0x00209A0000000000   /* 0x18 64-bit code */
    .quad 0x0000920000000000   /* 0x20 64-bit data */
gdt64_end:

    .global trampoline_end
trampoline_end:
