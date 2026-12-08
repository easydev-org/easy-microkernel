/* Minimal service used by the init supervisor demo. Logs that it started, does
 * a tiny bit of work, and exits with a code. init spawns two of these, waits,
 * observes them exit, and restarts them to show supervision. */
#define SYS_LOG 1
#define SYS_EXIT 2
static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
long _start(void) {
    sc1(SYS_LOG, 0x9911);       /* SVC_UP */
    sc1(SYS_EXIT, 7);
    for (;;) {}
}