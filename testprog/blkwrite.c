/* Block write demo (ring 3): write a sector to disk, then read it back.
 *
 * Holds a Block WRITE cap (slot 1) + a shared page (slot 2). It:
 *   1. fills the shared page with a marker,
 *   2. SYS_BLK_WRITE(blk, sector=5, page)        (page -> disk),
 *   3. zeroes the page, SYS_BLK_READ(blk, 5, page)  (disk -> page),
 *   4. verifies the marker round-tripped.
 * The kernel also re-reads the sector afterwards to confirm persistence.
 *
 * Cap slots (0=clock): 1=Block(READ|WRITE), 2=page. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define DRV_REQ 60
#define DRV_REP 61
#define SECTOR 1800  /* scratch sector, well past the easyfs data (sectors 0..~10) */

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

static int tag_ok(const volatile unsigned char *p) {
    const char *m = "WRITTEN-BY-CLIENT";
    for (int i = 0; m[i]; i++) if (p[i] != (unsigned char)m[i]) return 0;
    return 1;
}

long _start(void) {
    sys_log(0x9001);                         /* BLKWR_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x9BAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* 1. fill page with marker */
    const char *m = "WRITTEN-BY-CLIENT";
    for (int i = 0; m[i]; i++) page[i] = (unsigned char)m[i];
    for (int i = 18; i < 512; i++) page[i] = (unsigned char)(i & 0xff);

    /* 2. write page -> disk sector 5 (via ring-3 driver IPC) */
    long wcode = (long)(SECTOR * 8 + 0);
    sc3(SYS_SEND, DRV_REQ, -wcode - 2, -1);
    long rc = sc1(SYS_RECV, DRV_REP);
    if (rc != 0) { sys_log(0x9B01); sys_exit(); }
    sys_log(0x9002);                         /* BLKWR_WROTE */

    /* 3. zero the page, then read disk sector 5 back into it */
    for (int i = 0; i < 512; i++) page[i] = 0;
    sc3(SYS_SEND, DRV_REQ, (long)(SECTOR * 8 + 0), -1);
    rc = sc1(SYS_RECV, DRV_REP);
    if (rc != 0) { sys_log(0x9B02); sys_exit(); }

    /* 4. verify round-trip */
    if (tag_ok(page)) sys_log(0x9003);       /* BLKWR_ROUNDTRIP_OK */
    else sys_log(0x9B03);

    sc3(SYS_SEND, DRV_REQ, -1, -1);          /* stop the blk driver */
    sys_exit();
    return 0;
}
