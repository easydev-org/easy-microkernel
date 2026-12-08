/* Timer server (ring 3). Owns the timer *policy*: it binds the timer IRQ (line 0)
 * to a Notification capability, and on each tick updates a shared counter page.
 * Clients read the counter from shared memory (zero-copy, vDSO-style) and can
 * also poll the server over IPC. Proves IRQ delivery + timer accounting happen
 * entirely in a user-space server using capability primitives.
 *
 * Cap slots assigned by kernel: 1 = shared counter page, 2 = notification
 * (bound to IRQ0), 3 = ep94 SEND (reply to client).
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_OBJ_CREATE 20
#define SYS_IRQ_BIND 72
#define SYS_WAIT_NOTIFY 71

#define SHM_SLOT 1
#define NOTIF_SLOT 2
#define REPLY_EP 94
#define QUERY_EP 93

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

long _start(void) {
    sc1(SYS_LOG, 0x9401);                  /* TIMER_UP */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sc1(SYS_LOG, 0x94BAD); sc1(SYS_EXIT, 0); for (;;) {} }
    volatile unsigned long *ticks = (volatile unsigned long *)va;
    *ticks = 0;

    /* Bind timer IRQ (line 0) to a Notification we create ourselves. */
    long nslot = sc2(SYS_OBJ_CREATE, 5, 0x08 /*WRITE*/);
    if (nslot < 0) { sc1(SYS_LOG, 0x94BAD); sc1(SYS_EXIT, 0); for (;;) {} }
    if (sc2(SYS_IRQ_BIND, nslot, 0) != 0) { sc1(SYS_LOG, 0x94BAD); sc1(SYS_EXIT, 0); for (;;) {} }
    sc1(SYS_LOG, 0x9402);                  /* TIMER_IRQ_BOUND */

    /* Count a bounded number of ticks, then serve one query with the count. */
    for (int i = 0; i < 5; i++) {
        sc1(SYS_WAIT_NOTIFY, nslot);       /* block until next timer tick */
        *ticks = *ticks + 1;
    }
    sc1(SYS_LOG, 0x9403);                  /* TIMER_GOT_TICKS */

    long q = sc1(SYS_RECV, QUERY_EP);      /* wait for client query */
    (void)q;
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_SEND), "D"((long)REPLY_EP), "S"(*ticks), "d"((long)-1)
                     : "memory", "rcx", "r11");
    sc1(SYS_LOG, 0x9404);                  /* TIMER_DONE */
    sc1(SYS_EXIT, 0);
    for (;;) {}
}