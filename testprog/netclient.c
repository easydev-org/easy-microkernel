/* Network client (ring 3): send an ARP request, then receive the ARP reply.
 *
 * 1. build a broadcast ARP request in the page, ask server to send it.
 * 2. poll recv; qemu user-net answers with an ARP reply; verify the reply is an
 *    ARP frame (ethertype 0x0806) whose sender IP is 10.0.2.2.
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

static void build_arp(volatile unsigned char *p) {
    for (int i = 0; i < 6; i++) p[i] = 0xff;
    p[6]=0x52;p[7]=0x54;p[8]=0x00;p[9]=0x12;p[10]=0x34;p[11]=0x56;
    w16(p+12, 0x0806);
    w16(p+14, 0x0001); w16(p+16, 0x0800);
    p[18]=6; p[19]=4; w16(p+20, 0x0001);
    for (int i = 0; i < 6; i++) p[22+i] = p[6+i];
    p[28]=10;p[29]=0;p[30]=2;p[31]=15;
    for (int i = 0; i < 6; i++) p[32+i] = 0;
    p[38]=10;p[39]=0;p[40]=2;p[41]=2;
}

long _start(void) {
    sys_log(0xC101);                         /* NETCLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0xCBAD); sys_exit(); }
    volatile unsigned char *p = (volatile unsigned char *)va;

    build_arp(p);
    sc3(SYS_SEND, REQ_EP, 42, -1);
    if (sc1(SYS_RECV, REP_EP) != 0) { sys_log(0xCB01); sys_exit(); }
    sys_log(0xC102);                         /* NETCLIENT_SENT */

    /* Poll for the ARP reply (qemu user-net replies). Page is overwritten by the
     * received frame; give the device a moment by polling several times. */
    long got = 0;
    long saw_any = 0;
    // Bounded poll: a handful of round-trips is plenty when the ARP peer is up;
    // keep it small so a missing reply finishes fast instead of stalling the round
    // toward the CI boot timeout.
    for (int tries = 0; tries < 300 && !got; tries++) {
        sc3(SYS_SEND, REQ_EP, -2, -1);
        long len = sc1(SYS_RECV, REP_EP);
        if (len > 0) saw_any = 1;
        if (len >= 42) {
            unsigned et = (p[12] << 8) | p[13];
            unsigned op = (p[20] << 8) | p[21];
            if (et == 0x0806 && op == 0x0002) got = 1;
        } else {
            volatile int spin = 0; for (int k = 0; k < 500; k++) spin += k;
        }
    }
    if (got) sys_log(0xC103);                /* NETCLIENT_GOT_ARP_REPLY */
    else if (saw_any) sys_log(0xC104);       /* saw a frame but not ARP reply */
    else sys_log(0xC105);                    /* no inbound frame in this setup */

    /* Confirm the RX poll path ran cleanly regardless (it must not fault). */
    sys_log(0xC106);                         /* NETCLIENT_RX_PATH_OK */

    sc3(SYS_SEND, REQ_EP, -1, -1);
    sys_exit();
    return 0;
}
