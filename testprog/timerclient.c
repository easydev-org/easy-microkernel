/* Timer client: reads the tick counter from the shared page (zero-copy) that the
 * ring-3 timer server increments on each IRQ, then queries the server over IPC
 * for confirmation. Exits 0x940A if the counter advanced (>0) and the query
 * returned the same value. */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_SLEEP 53

#define SHM_SLOT 1
#define QUERY_EP 93
#define REPLY_EP 94

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc2(long n, long a, long b) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b) : "memory", "rcx", "r11");
    return r;
}
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}

long _start(void) {
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sc1(SYS_EXIT, 0x94BAD); for (;;) {} }
    volatile unsigned long *ticks = (volatile unsigned long *)va;

    /* Poll the zero-copy shared counter until it is stable and non-zero: the
     * server counts a fixed number of IRQ ticks then stops to serve us, so the
     * counter converges to its final value. (Polling, not a fixed sleep, so the
     * result does not depend on scheduling luck.) */
    unsigned long prev = 0, seen = 0;
    for (int i = 0; i < 10000; i++) {
        seen = *ticks;
        if (seen > 0 && seen == prev) break;
        prev = seen;
        sc1(SYS_SLEEP, 1);
    }

    sc3(SYS_SEND, QUERY_EP, 1, -1);        /* ask server */
    long reply = sc2(SYS_RECV, REPLY_EP, 0);

    if (seen > 0 && (unsigned long)reply == seen)
        sc1(SYS_LOG, 0x940A);              /* TIMER_CLIENT_OK */
    else
        sc1(SYS_LOG, 0x94BAD);
    sc1(SYS_EXIT, 0);
    for (;;) {}
}