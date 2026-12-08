/* Pure context-switch cost: two tasks that just yield to each other N times
 * (no IPC data, no capability checks). Client times N yields and exits with
 * cycles/op. Compare to the IPC round-trip to see how much is context switching
 * (CR3 reload + FPU save/restore) vs IPC-specific logic. */
#define SYS_EXIT 2
#define SYS_YIELD 52

static inline long sc1(long n) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n) : "memory", "rcx", "r11");
    return r;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define N 1000
#ifdef PEER
long _start(void) {
    /* Peer yields N times then exits; interleaves with the client so each yield
     * is a real context switch while both are alive. */
    for (int i = 0; i < N; i++) sc1(SYS_YIELD);
    __asm__ volatile("int $0x80" :: "a"(SYS_EXIT), "D"(0L) : "memory", "rcx", "r11");
    for (;;) {}
}
#else
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) sc1(SYS_YIELD);
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    __asm__ volatile("int $0x80" :: "a"(SYS_EXIT), "D"(per) : "memory", "rcx", "r11");
    for (;;) {}
}
#endif