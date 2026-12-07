/* Ring-3 virtio-blk driver (legacy v1 MMIO).
 *
 * This is a REAL user-space driver: the kernel gives it (a) a Device capability
 * whose MMIO window it maps with SYS_DEVICE_MAP, and (b) shared pages whose
 * physical addresses it learns via SYS_SHARED_PHYS to build DMA rings. The driver
 * itself programs the virtio registers and polls the used ring — the kernel has
 * ZERO virtio code.
 *
 * It exposes a block-service protocol over endpoints:
 *   req  : client -> send(60, sector)
 *   serve: driver reads the sector into the data page (shared with client)
 *   ack  : driver -> send(61, status)
 *
 * Cap slots (0=clock): 1=Device(blk), 2=queue page, 3=data page,
 *                      4=ep60 RECV, 5=ep61 SEND.
 *
 * WARNING: this is a faithful port; the kernel no longer touches virtio. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_DEVICE_MAP 40
#define SYS_SHARED_PHYS 41

/* Shared page = 8 sectors (4096B). Protocol: word = sector*8 + slot (read);
 * negative word = -(sector*8+slot)-2 (write). The driver reads/writes 512 bytes
 * at slot*512 in the data page, so a caller can assemble/disassemble up to 8
 * sectors in one page. */

#define DEV_SLOT 1
#define QPAGE_SLOT 2
#define DATA_SLOT 3
#define REQ_EP 60
#define REP_EP 61

/* virtio-mmio regs (legacy v1) */
#define R_MAGIC     0x000
#define R_VERSION   0x004
#define R_DEVICE_ID 0x008
#define R_DEVFEA    0x010
#define R_DRVFEA    0x020
#define R_GPSIZE    0x028
#define R_QSEL      0x030
#define R_QNUMMAX   0x034
#define R_QNUM      0x038
#define R_QALIGN    0x03c
#define R_QPFN      0x040
#define R_QNOTIFY   0x050
#define R_ISTATUS   0x060
#define R_IACK      0x064
#define R_STATUS    0x070

#define S_ACK      1
#define S_DRIVER   2
#define S_OK       4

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

static inline unsigned rd(unsigned long b, unsigned o) {
    return *(volatile unsigned *)(b + o);
}
static inline void wr(unsigned long b, unsigned o, unsigned v) {
    *(volatile unsigned *)(b + o) = v;
}

struct desc { unsigned long addr; unsigned len; unsigned short flags, next; };

/* We lay out a legacy virtqueue in the queue page (phys==virt, identity):
 *   desc[8] (128B) | avail | used  — but the device needs one contiguous region
 *   addressed by QUEUE_PFN. We build it inside the queue page. */
static unsigned long g_base;     /* MMIO VA */
static unsigned long g_qphys;    /* queue page phys */
static unsigned long g_qva;      /* queue page VA (for CPU access) */
static unsigned long g_desc, g_avail, g_used;
static unsigned short g_qnum = 8;
static unsigned short g_last_used = 0;

static int setup(void) {
    g_base = sc1(SYS_DEVICE_MAP, DEV_SLOT);
    if (g_base == (unsigned long)-1) return -1;
    g_qphys = sc1(SYS_SHARED_PHYS, QPAGE_SLOT);
    if (g_qphys == (unsigned long)-1) return -1;
    g_qva = sc1(SYS_SHARED_MAP, QPAGE_SLOT);
    if (g_qva == (unsigned long)-1) return -1;

    /* CPU-visible ring structures live at g_qva (virtual); the device needs the
     * physical addresses (same offsets) in QUEUE_PFN and descriptor addr fields. */
    g_desc  = g_qva;
    g_avail = g_qva + 128;
    g_used  = g_qva + 2048;

    /* init device */
    wr(g_base, R_STATUS, 0);
    wr(g_base, R_STATUS, S_ACK);
    wr(g_base, R_STATUS, S_ACK | S_DRIVER);
    (void)rd(g_base, R_DEVFEA);
    wr(g_base, R_DRVFEA, 0);
    wr(g_base, R_GPSIZE, 4096);
    wr(g_base, R_QSEL, 0);
    unsigned qmax = rd(g_base, R_QNUMMAX);
    if (qmax == 0) return -2;
    if (qmax < g_qnum) g_qnum = (unsigned short)qmax;
    wr(g_base, R_QNUM, g_qnum);
    wr(g_base, R_QALIGN, 2048);   /* used ring at offset 2048 within one page */
    wr(g_base, R_QPFN, (unsigned)(g_qphys / 4096));
    wr(g_base, R_STATUS, S_ACK | S_DRIVER | S_OK);
    return 0;
}

/* read one 512B sector from disk into dst (data page) */
static int read_sector(unsigned long sector, unsigned long dst_va) {
    unsigned long req_v = g_qva + 3072, req_p = g_qphys + 3072;
    unsigned long data_v = req_v + 16, data_p = req_p + 16;
    unsigned long status_v = req_v + 16 + 512, status_p = req_p + 16 + 512;
    *(volatile unsigned *)(req_v + 0) = 0;      /* type = in */
    *(volatile unsigned *)(req_v + 4) = 0;
    *(volatile unsigned long *)(req_v + 8) = sector;
    *(volatile unsigned char *)status_v = 0xff;

    struct desc *d = (struct desc *)g_desc;
    d[0] = (struct desc){ req_p, 16, 1, 1 };
    d[1] = (struct desc){ data_p, 512, 1 | 2, 2 };
    d[2] = (struct desc){ status_p, 1, 2, 0 };

    volatile unsigned short *avail = (volatile unsigned short *)g_avail;
    unsigned short idx = avail[1];
    avail[2 + (idx % g_qnum)] = 0;
    __sync_synchronize();
    avail[1] = (unsigned short)(idx + 1);
    __sync_synchronize();
    wr(g_base, R_QNOTIFY, 0);

    volatile unsigned short *used = (volatile unsigned short *)g_used;
    unsigned long spins = 0;
    while (used[1] == g_last_used) { if (++spins > 200000000UL) return -1; }
    g_last_used = used[1];
    unsigned isr = rd(g_base, R_ISTATUS);
    wr(g_base, R_IACK, isr);
    if (*(volatile unsigned char *)status_v != 0) return -2;

    volatile unsigned char *src = (volatile unsigned char *)data_v;
    volatile unsigned char *dst = (volatile unsigned char *)dst_va;
    for (int i = 0; i < 512; i++) dst[i] = src[i];
    return 0;
}

/* write 512 bytes from src (data page) to `sector`. */
static int write_sector(unsigned long sector, unsigned long src_va) {
    unsigned long req_v = g_qva + 3072, req_p = g_qphys + 3072;
    unsigned long data_v = req_v + 16, data_p = req_p + 16;
    unsigned long status_v = req_v + 16 + 512, status_p = req_p + 16 + 512;
    volatile unsigned char *src = (volatile unsigned char *)src_va;
    volatile unsigned char *d = (volatile unsigned char *)data_v;
    for (int i = 0; i < 512; i++) d[i] = src[i];
    *(volatile unsigned *)(req_v + 0) = 1;      /* type = out (write) */
    *(volatile unsigned *)(req_v + 4) = 0;
    *(volatile unsigned long *)(req_v + 8) = sector;
    *(volatile unsigned char *)status_v = 0xff;

    struct desc *dp = (struct desc *)g_desc;
    dp[0] = (struct desc){ req_p, 16, 1, 1 };
    dp[1] = (struct desc){ data_p, 512, 1, 2 };        /* no WRITE: guest->device */
    dp[2] = (struct desc){ status_p, 1, 2, 0 };

    volatile unsigned short *avail = (volatile unsigned short *)g_avail;
    unsigned short idx = avail[1];
    avail[2 + (idx % g_qnum)] = 0;
    __sync_synchronize();
    avail[1] = (unsigned short)(idx + 1);
    __sync_synchronize();
    wr(g_base, R_QNOTIFY, 0);

    volatile unsigned short *used = (volatile unsigned short *)g_used;
    unsigned long spins = 0;
    while (used[1] == g_last_used) { if (++spins > 200000000UL) return -1; }
    g_last_used = used[1];
    unsigned isr = rd(g_base, R_ISTATUS);
    wr(g_base, R_IACK, isr);
    if (*(volatile unsigned char *)status_v != 0) return -2;
    return 0;
}

long _start(void) {
    sys_log(0xD001);                          /* BLKDRV_UP */
    if (setup() != 0) { sys_log(0xDBAD); sys_exit(); }
    sys_log(0xD002);                          /* BLKDRV_READY */
    unsigned long dva = sc1(SYS_SHARED_MAP, DATA_SLOT);
    if (dva == (unsigned long)-1) { sys_log(0xDBAD); sys_exit(); }

    for (;;) {
        long w = sc1(SYS_RECV, REQ_EP);
        if (w == -1) break;
        int rc;
        int write = 0;
        long code = w;
        if (w < 0) { write = 1; code = -w - 2; }
        unsigned long sector = (unsigned long)(code / 8);
        unsigned long slot = (unsigned long)(code % 8);
        unsigned long off = slot * 512;
        if (!write) rc = read_sector(sector, dva + off);
        else rc = write_sector(sector, dva + off);
        sc3(SYS_SEND, REP_EP, rc, -1);
    }
    sys_log(0xD003);                          /* BLKDRV_DONE */
    sys_exit();
    return 0;
}
