/* truest seL4-parity IPC bench: client Call + server ReplyRecv, 2 syscalls/rt.
 *
 * seL4's server uses seL4_ReplyRecv: ONE syscall that replies to the caller AND
 * waits for the next message (direct hand-off). Our earlier syscallbench used a
 * separate RECV then REPLY (3 syscalls/round-trip). This uses SYS_REPLY_RECV
 * (rdi=recv_ep, rdx=reply word) so the round-trip is exactly Call + ReplyRecv,
 * matching sel4bench's workload AND syscall count.
 *
 *  Client: loop N { w = SYS_CALL(req_ep, rep_ep, i) }
 *  Server: w = SYS_RECV(req_ep); loop { w = SYS_REPLY_RECV(req_ep, w+1) }
 */
#define SYS_EXIT       2
#define SYS_RECV       11
#define SYS_CALL       58
#define SYS_REPLY_RECV 66
#define SYS_DISABLE_FPU 67

static inline long sc3(long n, long a, long b, long c) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "rcx", "r11", "memory");
    return ret;
}
static inline long sc1(long n, long a) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a) : "rcx", "r11", "memory");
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
    sc1(SYS_DISABLE_FPU, 0);                 /* match sel4bench: FPU off */
    long w = sc1(SYS_RECV, REQ_EP);          /* first request */
    for (;;) {
        if (w == 0xDEAD) break;
        /* reply w+1 to caller + receive next, in one syscall */
        w = sc3(SYS_REPLY_RECV, REQ_EP, 0, w + 1);
    }
    sc1(SYS_EXIT, 0);
    for (;;) {}
}
#else
long _start(void) {
    sc1(SYS_DISABLE_FPU, 0);                 /* match sel4bench: FPU off */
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
