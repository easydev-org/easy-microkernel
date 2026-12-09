/* Fair seL4-equivalent IPC benchmark using the `syscall`/`sysret` fastpath.
 *
 * Identical to callbench.c but issues the SYSCALL instruction (fastpath) instead
 * of `int 0x80` (which is a KVM VM-exit). Same SYS_CALL/SYS_REPLY protocol, so
 * the comparison against sel4bench's seL4_Call+seL4_ReplyRecv (which also uses
 * `syscall`) is apples-to-apples *including the trap mechanism*.
 *
 * `syscall` ABI (matches our syscall_entry): rax=number, rdi/rsi/rdx=args,
 * return in rax. RCX and R11 are clobbered by the instruction (hold RIP/RFLAGS).
 */
#define SYS_EXIT  2
#define SYS_RECV  11
#define SYS_CALL  58
#define SYS_REPLY 89

static inline long sc3(long n, long a, long b, long c) {
    register long r10 __asm__("r10") = 0; /* unused, keeps ABI simple */
    long ret;
    __asm__ volatile("syscall"
                     : "=a"(ret)
                     : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10)
                     : "rcx", "r11", "memory");
    return ret;
}
static inline long sc1(long n, long a) {
    long ret;
    __asm__ volatile("syscall"
                     : "=a"(ret)
                     : "a"(n), "D"(a)
                     : "rcx", "r11", "memory");
    return ret;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define REQ_EP 6
#define REP_EP 7
#define N 1000

#ifdef SERVER
long _start(void) {
    for (;;) {
        long w = sc1(SYS_RECV, REQ_EP);
        if (w == 0xDEAD) break;
        sc1(SYS_REPLY, w + 1);
    }
    sc1(SYS_EXIT, 0);
    for (;;) {}
}
#else
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) {
        sc3(SYS_CALL, REQ_EP, REP_EP, (long)i);
    }
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    sc1(SYS_EXIT, (long)per);
    for (;;) {}
}
#endif
