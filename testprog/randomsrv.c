/* M7 random resource server (ring 3).
 *
 * Holds RECV on endpoint 10 and SEND on endpoint 11. Loop:
 *   req  = recv(10)      // blocks until a client asks
 *   rnd  = xorshift(req) // service-specific work
 *   send(11, rnd)        // reply
 * After serving N requests it exits.
 *
 * This is the first real ring-3 resource server: a client reaches it only via
 * capabilities (SEND to ep10, RECV on ep11), never a global name. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11

#define REQ_EP 10
#define REP_EP 11
#define N_REQ 4

static inline long sys_recv(long ep) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_RECV), "D"(ep)
                     : "memory", "rcx", "r11");
    return r;
}
static inline long sys_send(long ep, long word) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_SEND), "D"(ep), "S"(word),
                     "d"(-1L)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long tag) {
    __asm__ volatile("int $0x80" :: "a"((long)SYS_LOG), "D"(tag) : "memory", "rcx", "r11");
}
static void sys_exit(void) {
    __asm__ volatile("int $0x80" :: "a"((long)SYS_EXIT) : "memory", "rcx", "r11");
    for (;;) {}
}

static unsigned long xorshift(unsigned long *s) {
    unsigned long x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    return x;
}

long _start(void) {
    sys_log(0x5001);                 /* RAND_SERVER_UP */
    unsigned long state = 0x9e3779b97f4a7c15UL;
    for (int i = 0; i < N_REQ; i++) {
        long req = sys_recv(REQ_EP); /* block for a client request */
        unsigned long r = xorshift(&state) ^ (unsigned long)req;
        sys_send(REP_EP, (long)r);   /* reply */
    }
    sys_log(0x5002);                 /* RAND_SERVER_DONE */
    sys_exit();
    return 0;
}
