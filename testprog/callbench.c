/* Fair seL4-equivalent IPC benchmark: one Call + one Reply per round-trip.
 *
 * seL4's sel4bench measures a `seL4_Call` (client->server) and a `seL4_ReplyRecv`
 * (server->client) — exactly TWO syscalls per round-trip, each a direct
 * hand-off that switches to the peer. Our ipcbench uses SEND+RECV on each side
 * (FOUR syscalls), so it is not the same workload. This program uses SYS_CALL /
 * SYS_REPLY (the seL4-style atomic call + one-shot reply), so comparing its
 * cycles/round-trip to seL4's Call+ReplyRecv is apples-to-apples.
 *
 * Server: loop { w = recv_call(); reply(w+1) }   (SYS_RECV then SYS_REPLY)
 * Client: loop N { w = SYS_CALL(req_ep, rep_ep, i) }
 */
#define SYS_EXIT  2
#define SYS_RECV  11
#define SYS_CALL  58
#define SYS_REPLY 89

static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define REQ_EP 6      /* client -> server  (SEND) */
#define REP_EP 7      /* server -> client  (reply side / RECV)  */
#define N 1000

#ifdef SERVER
long _start(void) {
    for (;;) {
        long w = sc1(SYS_RECV, REQ_EP);       /* block for a Call */
        if (w == 0xDEAD) break;
        sc1(SYS_REPLY, w + 1);                 /* reply via one-shot binding */
    }
    sc1(SYS_EXIT, 0);
    for (;;) {}
}
#else
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) {
        sc3(SYS_CALL, REQ_EP, REP_EP, (long)i);   /* atomic send + wait reply */
    }
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    sc1(SYS_EXIT, (long)per);                     /* exit code = cycles/round-trip */
    for (;;) {}
}
#endif
