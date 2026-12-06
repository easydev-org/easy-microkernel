/* Network server (ring 3): send AND receive Ethernet frames via a Net cap.
 *
 * Protocol (ep80/ep81), shared page slot 2:
 *   req  =  len >= 0 : send len bytes from the page; reply status (0 ok)
 *   req  =  -2       : poll for a received frame; reply = length (0 = none),
 *                       frame bytes written into the page
 *   req  =  -1       : stop
 *
 * Cap slots (0=clock): 1=Net(READ|WRITE), 2=page, 3=ep80 RECV, 4=ep81 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_NET_SEND 36
#define SYS_NET_RECV 37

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
        long req = sc1(SYS_RECV, REQ_EP);
        if (req == -1) break;
        if (req == -2) {                     /* poll recv */
            long len = sc3(SYS_NET_RECV, NET_SLOT, PAGE_SLOT, 0);
            sc3(SYS_SEND, REP_EP, len, -1);
            continue;
        }
        /* send req bytes */
        long rc = sc3(SYS_NET_SEND, NET_SLOT, req, PAGE_SLOT);
        sc3(SYS_SEND, REP_EP, rc, -1);
        if (rc == 0) sys_log(0xC002);        /* NETSERVER_SENT */
    }
    sys_log(0xC003);                         /* NETSERVER_DONE */
    sys_exit();
    return 0;
}
