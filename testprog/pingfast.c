/* Syscall-fastpath entry cost: N bare SYS_PING calls (no scheduling, no switch),
 * over the `syscall` instruction. Isolates the pure entry+dispatch+sysret cost so
 * the switch cost can be obtained as (yield-op − ping).
 * Exits with cycles/op packed into the exit code.
 */
#define SYS_EXIT 2
#define SYS_PING 57

static inline long sc0(long n) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n) : "rcx", "r11", "memory");
    return ret;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define N 100000
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) sc0(SYS_PING);
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"((long)SYS_EXIT), "D"(per) : "rcx", "r11", "memory");
    for (;;) {}
}
