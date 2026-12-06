/* Network server (ring 3): sends Ethernet frames via a Net capability.
 *
 * Protocol (ep80/ep81), shared page slot 2:
 *   req  : client -> send(80, frame_len)      (frame bytes already in the page)
 *   serve: server -> SYS_NET_SEND(net_slot, frame_len, page_slot)
 *   reply: server -> send(81, status)
 *
 * Cap slots (0=clock): 1=Net(WRITE), 2=page, 3=ep80 RECV, 4=ep81 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_NET_SEND 36

#define NET_SLOT 1
#define PAGE_SLOT 2
#define REQ_EP 80
#define REP_EP 81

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
    sys_log(0xC001);                         /* NETSERVER_UP */
    for (;;) {
        long len = sc1(SYS_RECV, REQ_EP);
        if (len < 0) break;
        long rc = sc3(SYS_NET_SEND, NET_SLOT, len, PAGE_SLOT);
        sc3(SYS_SEND, REP_EP, rc, -1);
        if (rc == 0) sys_log(0xC002);        /* NETSERVER_SENT */
    }
    sys_log(0xC003);                         /* NETSERVER_DONE */
    sys_exit();
    return 0;
}
