/* M5 spinner task (ring 3): a CPU-bound loop that NEVER calls a blocking
 * syscall. Without preemption it would monopolize the CPU forever. With the
 * timer driving preemptive round-robin it gets interrupted, other tasks run,
 * and it still eventually finishes (logging at start and end). */

static void sys_log(long tag) {
    __asm__ volatile("int $0x80" :: "a"(1L), "D"(tag) : "memory", "rcx", "r11");
}
static void sys_exit(void) {
    __asm__ volatile("int $0x80" :: "a"(2L) : "memory", "rcx", "r11");
    for (;;) {}
}

long _start(void) {
    sys_log(0x3001);                 /* SPIN_START */
    volatile unsigned long acc = 0;
    for (unsigned long i = 0; i < 200000000UL; i++) {
        acc += i;
    }
    if (acc != 0)                    /* always true; keeps the loop from eliding */
        sys_log(0x3002);             /* SPIN_DONE */
    sys_exit();
    return 0;
}
