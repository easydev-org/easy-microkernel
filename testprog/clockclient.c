/* M6 clock-page client (ring 3): reads the shared read-only clock page at
 * CLOCK_VA directly from memory — NO syscall, NO IPC. It samples ticks, busy-
 * waits (so the timer advances the page behind it), samples again, and logs
 * whether time actually progressed. This proves the vDSO-style shared page
 * works: high-frequency time reads never cross the kernel. */

#define CLOCK_VA 0x8020000000UL

struct clock_page {
    unsigned long magic;
    unsigned long ticks;
    unsigned long hz;
    unsigned long seconds;
    unsigned long millis;
};

static void sys_log(long tag) {
    __asm__ volatile("int $0x80" :: "a"(1L), "D"(tag) : "memory", "rcx", "r11");
}
static void sys_exit(void) {
    __asm__ volatile("int $0x80" :: "a"(2L) : "memory", "rcx", "r11");
    for (;;) {}
}

long _start(void) {
    volatile struct clock_page *cp = (volatile struct clock_page *)CLOCK_VA;

    sys_log(0x4001);                 /* CLOCK_START */

    if (cp->magic != 0x434c4f434b000001UL) {
        sys_log(0x4004);             /* CLOCK_BADMAGIC */
        sys_exit();
    }

    unsigned long t0 = cp->ticks;
    /* Busy-wait a bounded number of iterations; the preemptive timer keeps
     * firing (this task is ring 3) and updates the shared page. */
    volatile unsigned long spin = 0;
    for (unsigned long i = 0; i < 50000000UL; i++)
        spin += i;

    unsigned long t1 = cp->ticks;
    if (t1 > t0)
        sys_log(0x4002);             /* CLOCK_ADVANCED */
    else
        sys_log(0x4003);             /* CLOCK_STUCK */

    sys_log((long)(cp->seconds & 0xFFFF)); /* report current seconds */

    sys_exit();
    return 0;
}
