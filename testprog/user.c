/* Ring-3 test program for M3.
 *
 * It runs at CPL=3 and:
 *   1. issues `int 0x80` (syscall #1) so the kernel logs "from ring3",
 *   2. writes its own .data (proves user pages are writable),
 *   3. deliberately dereferences an unmapped address to trigger #PF, which the
 *      kernel handles by killing this user task and resuming the kernel.
 *
 * Linked at 0x40000000 (non-PIE), freestanding, no libc.
 */

static long user_value = 0xABCD0001;

static long write_and_read(void) {
    user_value = 0xABCD0002;
    return user_value;
}

long _start(void) {
    /* syscall #1: log a line from ring 3 */
    __asm__ volatile(
        "mov $1, %%rax\n"
        "mov $0x1234, %%rdi\n"
        "int $0x80\n"
        ::: "rax", "rdi", "memory");

    long v = write_and_read();
    if (v != 0xABCD0002)
        return -1;

    /* syscall #2: another log so we can count two ring-3 entries */
    __asm__ volatile(
        "mov $2, %%rax\n"
        "mov $0x5678, %%rdi\n"
        "int $0x80\n"
        ::: "rax", "rdi", "memory");

    /* deliberate fault: read from an unmapped high address */
    volatile long *bad = (volatile long *)0x7FFF00000000UL;
    (void)*bad;

    return 0; /* not reached */
}
