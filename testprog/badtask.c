/* Fault-injection: deliberately access an unmapped address. The kernel's #PF
 * handler must kill THIS task (not the kernel), letting the rest of the system
 * keep running. If the kernel instead crashed, the whole boot would stop. */
#define SYS_LOG 1
#define SYS_EXIT 2
static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
long _start(void) {
    sc1(SYS_LOG, 0x9601);                 /* BADTASK_START */
    /* Write to an unmapped user address (well above any mapped user space). */
    volatile unsigned long *p = (volatile unsigned long *)0xdead0000UL;
    *p = 0x41414141;                      /* -> #PF -> kernel kills this task */
    sc1(SYS_LOG, 0x9602);                 /* should never reach here */
    sc1(SYS_EXIT, 0);
    for (;;) {}
}