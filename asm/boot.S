.att_syntax prefix
/* Minimal PVH boot stub: 32-bit entry -> identity-map 1 GiB with 2 MiB pages ->
 * enter long mode -> jump to 64-bit Rust kmain.
 * QEMU `-machine microvm -kernel <elf>` scans the Xen PVH note for the 32-bit entry. */

    .section .note.Xen, "a"
    .align 4
    .long 4
    .long 4
    .long 18            /* XEN_ELFNOTE_PHYS32_ENTRY */
    .asciz "Xen"
    .align 4
    .long _start32

    .section .text
    .code32
    .global _start32
_start32:
    cli
    /* QEMU's PVH loader passes a pointer to hvm_start_info in %ebx.
       Stash it now; every later instruction is free to clobber %ebx. */
    movl %ebx, saved_start_info
    movl $stack_top32, %esp

    /* Zero the page tables (they live in .bss, but be explicit). */
    movl $boot_pml4, %edi
    xorl %eax, %eax
    movl $(4096*3/4), %ecx
    rep stosl

    /* PML4[0] -> PDPT */
    movl $boot_pdpt, %eax
    orl  $0x3, %eax
    movl %eax, boot_pml4
    /* PDPT[0] -> PD */
    movl $boot_pd, %eax
    orl  $0x3, %eax
    movl %eax, boot_pdpt

    /* PD: 512 entries of 2 MiB huge pages => identity map first 1 GiB */
    movl $boot_pd, %edi
    xorl %ecx, %ecx
1:
    movl %ecx, %eax
    shll $21, %eax              /* eax = i * 2 MiB */
    orl  $0x83, %eax            /* present | writable | huge */
    movl %eax, (%edi)
    movl $0, 4(%edi)
    addl $8, %edi
    incl %ecx
    cmpl $512, %ecx
    jb 1b

    /* CR3 = PML4 */
    movl $boot_pml4, %eax
    movl %eax, %cr3

    /* CR4.PAE = 1 */
    movl %cr4, %eax
    orl $(1 << 5), %eax
    movl %eax, %cr4

    /* EFER.LME = 1 */
    movl $0xC0000080, %ecx
    rdmsr
    orl $(1 << 8), %eax
    wrmsr

    /* CR0.PG = 1 (also ensure PE already set) */
    movl %cr0, %eax
    orl $0x80000001, %eax
    movl %eax, %cr0

    lgdt gdt64_ptr
    ljmp $0x08, $_start64

    .code64
    .global _start64
_start64:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movw %ax, %fs
    movw %ax, %gs
    movq $stack_top64, %rsp
    xorq %rbp, %rbp
    /* pass the saved hvm_start_info pointer as the first (SysV) argument */
    movl saved_start_info, %edi
    call kmain

1:  cli
    hlt
    jmp 1b

    .section .rodata
    .align 16
gdt64:
    .quad 0x0000000000000000          /* null */
    .quad 0x00209A0000000000          /* 0x08: 64-bit code */
    .quad 0x0000920000000000          /* 0x10: data */
gdt64_ptr:
    .word gdt64_ptr - gdt64 - 1
    .quad gdt64

    .section .bss
    .align 8
saved_start_info:
    .skip 8
    .align 4096
    .global boot_pml4
boot_pml4:
    .skip 4096
boot_pdpt:
    .skip 4096
boot_pd:
    .skip 4096
    .align 16
stack32:
    .skip 65536
stack_top32:
    .align 16
stack64:
    .skip 65536
stack_top64:
