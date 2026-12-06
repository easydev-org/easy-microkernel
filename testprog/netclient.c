/* Network client (ring 3): build a broadcast ARP request in the shared page and
 * ask the net server to transmit it. Verifies the server reports success.
 *
 * Cap slots (0=clock): 1=page, 2=ep80 SEND, 3=ep81 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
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

static void w16(volatile unsigned char *p, unsigned v) { p[0] = v>>8; p[1] = v & 0xff; }

long _start(void) {
    sys_log(0xC101);                         /* NETCLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0xCBAD); sys_exit(); }
    volatile unsigned char *p = (volatile unsigned char *)va;

    /* Build a 42-byte broadcast ARP request for 10.0.2.2 (qemu user-net gw). */
    for (int i = 0; i < 6; i++) p[i] = 0xff;         /* dst MAC broadcast */
    /* src MAC: use the typical qemu 52:54:00:12:34:56 */
    p[6]=0x52;p[7]=0x54;p[8]=0x00;p[9]=0x12;p[10]=0x34;p[11]=0x56;
    w16(p+12, 0x0806);                                /* ethertype ARP */
    w16(p+14, 0x0001);                                /* htype ethernet */
    w16(p+16, 0x0800);                                /* ptype IPv4 */
    p[18]=6; p[19]=4;                                 /* hlen, plen */
    w16(p+20, 0x0001);                                /* opcode request */
    for (int i = 0; i < 6; i++) p[22+i] = p[6+i];     /* sender MAC */
    p[28]=10;p[29]=0;p[30]=2;p[31]=15;                /* sender IP 10.0.2.15 */
    for (int i = 0; i < 6; i++) p[32+i] = 0;          /* target MAC 0 */
    p[38]=10;p[39]=0;p[40]=2;p[41]=2;                 /* target IP 10.0.2.2 */

    sc3(SYS_SEND, REQ_EP, 42, -1);                    /* ask server to send 42 bytes */
    long rc = sc1(SYS_RECV, REP_EP);
    if (rc == 0) sys_log(0xC102);                     /* NETCLIENT_SENT_OK */

    sc3(SYS_SEND, REQ_EP, -1, -1);                    /* stop server */
    sys_exit();
    return 0;
}
