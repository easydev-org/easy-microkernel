/* Mount server (ring 3) that hands out a COMPLETE fs handle in one IPC message.
 *
 * It holds three capabilities that together are a usable filesystem handle:
 *   slot 1 = easyfs data page (SharedPage)
 *   slot 2 = ep50 SEND cap  (to send requests to the easyfs server)
 *   slot 3 = ep51 RECV cap  (to receive replies)
 * On request it transfers all three in a single message (cap array).
 *
 * Cap slots (0=clock): 1=page, 2=ep50 SEND, 3=ep51 RECV, 4=ep70 RECV, 5=ep71 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_RECV 11
#define SYS_SEND_CAPS 34

#define REQ_EP 70
#define REP_EP 71

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc4(long n, long a, long b, long c, long d) {
    long r;
    register long r10 __asm__("r10") = d;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

long _start(void) {
    sys_log(0x8201);                         /* MOUNTSRV2_UP */
    static unsigned long caps[3] = { 1, 2, 3 };  /* page, ep50 SEND, ep51 RECV */
    for (;;) {
        long req = sc1(SYS_RECV, REQ_EP);
        if (req == -1) break;
        /* Transfer all three caps in one message. */
        sc4(SYS_SEND_CAPS, REP_EP, req, (long)caps, 3);
    }
    sys_log(0x8202);                         /* MOUNTSRV2_DONE */
    sys_exit();
    return 0;
}
