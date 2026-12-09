/* Pure context-switch cost over the syscall/sysret fastpath: two tasks that
 * yield to each other N times. Identical to yieldbench.c but uses the `syscall`
 * instruction (not int 0x80, which is a KVM VM-exit). This measures the actual
 * switch cost (schedule + CR3/PCID + GPR/FPU swap + sysret), with the trap
 * mechanism held equal to seL4 (which also uses syscall/sysret).
 */
#define SYS_EXIT 2
#define SYS_YIELD 52
#define SYS_DISABLE_FPU 67

static inline long sc1(long n) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n) : "rcx", "r11", "memory");
    return ret;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define N 1000
#ifdef PEER
long _start(void) {
    sc1(SYS_DISABLE_FPU);
    for (int i = 0; i < N; i++) sc1(SYS_YIELD);
    sc1(SYS_EXIT);
    for (;;) {}
}
#else
long _start(void) {
    sc1(SYS_DISABLE_FPU);
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) sc1(SYS_YIELD);
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"((long)SYS_EXIT), "D"(per) : "rcx", "r11", "memory");
    for (;;) {}
}
#endif
