/* Ring-3 virtio-net driver (legacy v1 MMIO), TX + RX.
 *
 * The kernel has ZERO net code here: it hands a Device capability (MMIO window)
 * and several shared pages (whose physical addresses we learn via SYS_SHARED_PHYS
 * for DMA rings). This driver programs the device and polls the rings itself.
 *
 * It speaks the net-service protocol on ep80/ep81 (frame buffers in the data page):
 *   req >= 0            : transmit `req` bytes of the data page as one frame
 *   req == -2           : poll RX; if a frame arrived, copy it to the data page
 *                         and reply its length (0 if none)
 *   req == -1           : stop
 *   reply (ep81)        : status for TX (0 ok) or received length for RX poll
 * On startup it also writes its 6-byte MAC into data_page[0..6] and logs it.
 *
 * Cap slots (0=clock): 1=Device(net), 2=rxq page, 3=txq page, 4..7=rxbuf pages,
 *                      8=data page, 9=ep80 RECV, 10=ep81 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_DEVICE_MAP 40
#define SYS_SHARED_PHYS 41

#define DEV_SLOT 1
#define RXQ_SLOT 2
#define TXQ_SLOT 3
#define RXB0 4
#define DATA_SLOT 8
#define REQ_EP 80
#define REP_EP 81

/* legacy virtio-mmio regs */
#define R_MAGIC 0x000
#define R_DEVICE_ID 0x008
#define R_DEVFEA 0x010
#define R_DRVFEA 0x020
#define R_GPSIZE 0x028
#define R_QSEL 0x030
#define R_QNUMMAX 0x034
#define R_QNUM 0x038
#define R_QALIGN 0x03c
#define R_QPFN 0x040
#define R_QNOTIFY 0x050
#define R_ISTATUS 0x060
#define R_IACK 0x064
#define R_STATUS 0x070
#define R_MAC 0x100

#define S_ACK 1
#define S_DRIVER 2
#define S_OK 4
#define DESC_F_NEXT 1
#define DESC_F_WRITE 2

#define QN 2
#define RXBUFSZ 2048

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

static inline unsigned rd(unsigned long b, unsigned o) { return *(volatile unsigned *)(b + o); }
static inline void wr(unsigned long b, unsigned o, unsigned v) { *(volatile unsigned *)(b + o) = v; }

struct desc { unsigned long addr; unsigned len; unsigned short flags, next; };

static unsigned long g_base;     /* MMIO VA */
static unsigned long g_rxq_va;   /* RX queue page VA */
static unsigned long g_txq_va;   /* TX queue page VA */
static unsigned long g_rxbuf_va; /* RX buffers VA (first) */
static unsigned long g_rxbuf_pa; /* RX buffers PA (first) */
static unsigned long g_data_va;  /* data/frame page VA */
static unsigned short g_rx_last;

/* One legacy queue lives in a single page: desc[QN] (128B), avail at 256,
 * used at 2048 (QALIGN=2048). */
#define DESC_OFF 0
#define AVAIL_OFF 256
#define USED_OFF 2048
#define REQ_OFF 3072   /* tx request area in txq page */

static int setup(void) {
    g_base = sc1(SYS_DEVICE_MAP, DEV_SLOT);
    if (g_base == (unsigned long)-1) return -1;
    if (rd(g_base, R_MAGIC) != 0x74726976) return -2;

    unsigned long rxq_pa = sc1(SYS_SHARED_PHYS, RXQ_SLOT);
    unsigned long txq_pa = sc1(SYS_SHARED_PHYS, TXQ_SLOT);
    g_rxq_va = sc1(SYS_SHARED_MAP, RXQ_SLOT);
    g_txq_va = sc1(SYS_SHARED_MAP, TXQ_SLOT);
    g_rxbuf_va = sc1(SYS_SHARED_MAP, RXB0);
    g_rxbuf_pa = sc1(SYS_SHARED_PHYS, RXB0);
    g_data_va = sc1(SYS_SHARED_MAP, DATA_SLOT);
    if (rxq_pa == (unsigned long)-1 || txq_pa == (unsigned long)-1) return -3;
    if (g_rxq_va == (unsigned long)-1 || g_txq_va == (unsigned long)-1) return -3;
    if (g_rxbuf_va == (unsigned long)-1 || g_rxbuf_pa == (unsigned long)-1) return -3;
    if (g_data_va == (unsigned long)-1) return -3;

    wr(g_base, R_STATUS, 0);
    wr(g_base, R_STATUS, S_ACK);
    wr(g_base, R_STATUS, S_ACK | S_DRIVER);
    (void)rd(g_base, R_DEVFEA);
    wr(g_base, R_DRVFEA, 0);
    wr(g_base, R_GPSIZE, 4096);
    wr(g_base, R_QALIGN, 2048);

    /* RX queue 0 */
    wr(g_base, R_QSEL, 0);
    if (rd(g_base, R_QNUMMAX) < QN) return -4;
    wr(g_base, R_QNUM, QN);
    wr(g_base, R_QPFN, (unsigned)(rxq_pa / 4096));
    /* RX descs: each points at an RX buffer (physical), device writes */
    struct desc *rd0 = (struct desc *)(g_rxq_va + DESC_OFF);
    for (int i = 0; i < QN; i++) {
        rd0[i].addr = g_rxbuf_pa + (unsigned long)i * RXBUFSZ;
        rd0[i].len = RXBUFSZ;
        rd0[i].flags = DESC_F_WRITE;
        rd0[i].next = 0;
    }
    volatile unsigned short *rav = (volatile unsigned short *)(g_rxq_va + AVAIL_OFF);
    for (int i = 0; i < QN; i++) rav[2 + i] = (unsigned short)i;
    rav[1] = QN;
    g_rx_last = 0;

    /* TX queue 1 */
    wr(g_base, R_QSEL, 1);
    if (rd(g_base, R_QNUMMAX) < QN) return -4;
    wr(g_base, R_QNUM, QN);
    wr(g_base, R_QPFN, (unsigned)(txq_pa / 4096));

    wr(g_base, R_STATUS, S_ACK | S_DRIVER | S_OK);
    wr(g_base, R_QNOTIFY, 0);
    return 0;
}

static int tx(unsigned long len) {
    unsigned long tx_pa = sc1(SYS_SHARED_PHYS, TXQ_SLOT);
    /* header(12)+frame lives at data page; use a small tx scratch at REQ_OFF of
       txq page to hold header, but simplest: header+frame must be contiguous in
       DMA. Put a 12-byte zero header at REQ_OFF, frame copied after it. */
    unsigned long hdr_va = g_txq_va + REQ_OFF;
    unsigned long hdr_pa = tx_pa + REQ_OFF;
    for (int i = 0; i < 12; i++) *(volatile unsigned char *)(hdr_va + i) = 0;
    unsigned long fr_va = hdr_va + 12, fr_pa = hdr_pa + 12;
    volatile unsigned char *src = (volatile unsigned char *)g_data_va;
    volatile unsigned char *dst = (volatile unsigned char *)fr_va;
    for (unsigned long i = 0; i < len; i++) dst[i] = src[i];

    struct desc *d = (struct desc *)(g_txq_va + DESC_OFF);
    d[0].addr = hdr_pa; d[0].len = 12; d[0].flags = DESC_F_NEXT; d[0].next = 1;
    d[1].addr = fr_pa; d[1].len = (unsigned)len; d[1].flags = 0; d[1].next = 0;

    volatile unsigned short *av = (volatile unsigned short *)(g_txq_va + AVAIL_OFF);
    unsigned short idx = av[1];
    av[2 + (idx % QN)] = 0;
    __sync_synchronize();
    av[1] = (unsigned short)(idx + 1);
    __sync_synchronize();
    wr(g_base, R_QNOTIFY, 1);

    volatile unsigned short *used = (volatile unsigned short *)(g_txq_va + USED_OFF);
    unsigned short want = av[1];
    unsigned long spins = 0;
    while (used[1] != want) { if (++spins > 20000000UL) break; }
    unsigned isr = rd(g_base, R_ISTATUS);
    wr(g_base, R_IACK, isr);
    return 0;
}

/* Poll RX; if a frame arrived copy it to data page; return length (0 none). */
static long rx(void) {
    volatile unsigned short *used = (volatile unsigned short *)(g_rxq_va + USED_OFF);
    if (used[1] == g_rx_last) return 0;
    unsigned short slot = g_rx_last % QN;
    unsigned long base = (unsigned long)used + 4 + (unsigned long)slot * 8;
    unsigned id = *(volatile unsigned *)base;
    unsigned total = *(volatile unsigned *)(base + 4);
    g_rx_last++;
    /* strip 10-byte legacy virtio-net header */
    unsigned hdr = 10;
    long flen = (long)total - (long)hdr;
    if (flen < 0) flen = 0;
    volatile unsigned char *src = (volatile unsigned char *)(g_rxbuf_va + (unsigned long)id * RXBUFSZ + hdr);
    volatile unsigned char *dst = (volatile unsigned char *)g_data_va;
    for (long i = 0; i < flen; i++) dst[i] = src[i];
    /* re-post the buffer */
    volatile unsigned short *rav = (volatile unsigned short *)(g_rxq_va + AVAIL_OFF);
    unsigned short aidx = rav[1];
    rav[2 + (aidx % QN)] = (unsigned short)id;
    __sync_synchronize();
    rav[1] = (unsigned short)(aidx + 1);
    __sync_synchronize();
    wr(g_base, R_QNOTIFY, 0);
    return flen;
}

long _start(void) {
    sys_log(0xF001);                          /* NETDRV_UP */
    if (setup() != 0) { sys_log(0xFBA0); sys_exit(); }
    /* report MAC in the data page + log it */
    for (int i = 0; i < 6; i++)
        *(volatile unsigned char *)(g_data_va + i) =
            *(volatile unsigned char *)(g_base + R_MAC + i);
    sys_log(0xF002);                          /* NETDRV_READY */

    for (;;) {
        long w = sc1(SYS_RECV, REQ_EP);
        if (w == -1) break;
        if (w == -2) {
            long n = rx();
            sc3(SYS_SEND, REP_EP, n, -1);
        } else {
            tx((unsigned long)w);
            sc3(SYS_SEND, REP_EP, 0, -1);
        }
    }
    sys_log(0xF003);                          /* NETDRV_DONE */
    sys_exit();
    return 0;
}
