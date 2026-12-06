ENTRY(_start32)
SECTIONS {
  . = 0x100000;                 /* 1 MiB load address (matches microvm low memory) */

  /* The PVH note must be among the first bytes: the qemu microvm loader scans it
     to find the 32-bit entry point, and placing it after .bss bloats the file. */
  .note.Xen : { *(.note.Xen) }

  .text : { *(.text .text.*) }

  /* AP bring-up trampoline: copied to 0x8000 at runtime before SIPI. */
  .trampoline : {
    __trampoline_start = .;
    KEEP(*(.trampoline))
    __trampoline_end = .;
  }
  .rodata : { *(.rodata .rodata.*) }
  .data : { *(.data .data.*) }

  .bss : {
    __bss_start = .;
    *(.bss .bss.*)
    *(COMMON)
    __bss_end = .;
  }

  . = ALIGN(4096);
  __kernel_end = .;

  /DISCARD/ : {
    *(.comment)
    *(.eh_frame)
    *(.note.GNU-stack)
  }
}
