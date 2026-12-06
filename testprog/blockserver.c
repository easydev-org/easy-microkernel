/* M18 block-device server (ring 3).
 *
 * Exposes a real virtio-blk disk as a capability-mediated service. It holds a
 * Block capability (slot 1) and a shared-page capability (slot 2). Protocol:
 *   req  : client -> send(60, sector)          [IPC: just the sector number]
 *   serve: server -> SYS_BLK_READ(blk_slot, sector, page_slot)  [kernel reads disk
 *                   into the shared page's frame on the server's behalf]
 *   ack  : server -> send(61, status)          [IPC: just status]
 *   data : client reads the SAME shared page     [zero-copy, no disk data via IPC]
 *
 * Cap slots (0 = clock): 1 = Block, 2 = shared page, 3 = ep60 RECV, 4 = ep61 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_BLK_READ 31

#define BLK_SLOT 1
#define PAGE_SLOT 2
#define REQ_EP 60
#define REP_EP 61
#define N_REQ 2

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
    sys_log(0xF001);                         /* BLK_SERVER_UP */
    for (int i = 0; i < N_REQ; i++) {
        long sector = sc1(SYS_RECV, REQ_EP);         /* block for a client request */
        long rc = sc3(SYS_BLK_READ, BLK_SLOT, sector, PAGE_SLOT);
        sc3(SYS_SEND, REP_EP, rc, -1);               /* ack: 0 = ok */
    }
    sys_log(0xF002);                         /* BLK_SERVER_DONE */
    sys_exit();
    return 0;
}
