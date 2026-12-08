/* IPC round-trip latency microbenchmark (user space).
 *
 * Two tasks ping-pong over endpoints 6 and 7. The client sends a word on ep6 and
 * blocks on recv(ep7); the server recv(ep6) then send(ep7). The client times N
 * round-trips with rdtsc and logs the total + per-round-trip cycles via SYS_LOG
 * (tag 0x4000 | high bits, then more logs carry the raw number). Because the code
 * is identical for both builds, comparing the fastpath on/off kernel gives a real
 * cycles-per-IPC number rather than a guess.
 */
#define SYS_LOG   1
#define SYS_EXIT  2
#define SYS_SEND  10
#define SYS_RECV  11

static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define N 1000

#ifdef SERVER
long _start(void) {
    for (;;) {
        long w = sc3(SYS_RECV, 6, 0, 0);   /* wait for client's ping */
        if (w == 0xDEAD) break;            /* stop sentinel */
        sc3(SYS_SEND, 7, w + 1, (long)-1); /* pong */
    }
    sc3(SYS_EXIT, 0, 0, 0);
    for (;;) {}
}
#else
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) {
        sc3(SYS_SEND, 6, (long)i, (long)-1);   /* ping */
        sc3(SYS_RECV, 7, 0, 0);                /* wait pong */
    }
    unsigned long long t1 = rdtsc();
    unsigned long long total = t1 - t0;
    unsigned long long per = total / N;

    sc3(SYS_SEND, 6, 0xDEAD, (long)-1);        /* stop the server */
    sc3(SYS_EXIT, (long)per, 0, 0);            /* exit code = cycles per round-trip */
    for (;;) {}
}
#endif