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

    /* Give the timer server time to accumulate a few IRQ ticks. */
    sc1(SYS_SLEEP, 5);
    unsigned long seen = *ticks;           /* zero-copy read of shared counter */

    sc3(SYS_SEND, QUERY_EP, 1, -1);        /* ask server */
    long reply = sc2(SYS_RECV, REPLY_EP, 0);

    if (seen > 0 && (unsigned long)reply == seen)
        sc1(SYS_LOG, 0x940A);              /* TIMER_CLIENT_OK */
    else
        sc1(SYS_LOG, 0x94BAD);
    sc1(SYS_EXIT, 0);
    for (;;) {}
}