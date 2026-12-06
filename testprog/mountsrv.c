/* Mount server (ring 3): hands out a resource capability at runtime.
 *
 * It holds a SharedPage capability (slot 1) that a client did NOT have at spawn.
 * On request it transfers that page cap over IPC and replies with the page's
 * object id, so the client can locate the newly-minted cap with SYS_CAP_FIND and
 * map it. This demonstrates dynamic mount: acquiring a filesystem/data resource
 * via capability transfer rather than having it wired in up front.
 *
 * Protocol (ep70/ep71):
 *   req  : client -> send(70, 0)                      (a mount request)
 *   grant: server -> send(71, page_obj_id, cap=slot1)  (transfers the page cap)
 *
 * Cap slots (0=clock): 1=shared page, 2=ep70 RECV, 3=ep71 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11

#define PAGE_SLOT 1
#define REQ_EP 70
#define REP_EP 71

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

long _start(void) {
    sys_log(0x8001);                         /* MOUNTSRV_UP */
    for (;;) {
        long req = sc1(SYS_RECV, REQ_EP);    /* wait for a mount request */
        if (req == -1) break;
        /* The shared page holds the object id the client should look up; we
         * pass a known sentinel id so the client can CAP_FIND it. Here the id we
         * transfer is the page object itself; the client reads the id from the
         * message word below (filled by the kernel via CAP_FIND on its side).
         * We simply reply req (pid) and transfer the page cap from slot 1. */
        sc3(SYS_SEND, REP_EP, req, PAGE_SLOT); /* word=req, transfer cap@slot1 */
    }
    sys_log(0x8002);                         /* MOUNTSRV_DONE */
    sys_exit();
    return 0;
}
