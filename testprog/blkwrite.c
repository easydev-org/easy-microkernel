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
#define SYS_SHARED_MAP 24
#define SYS_BLK_READ 31
#define SYS_BLK_WRITE 35

#define BLK_SLOT 1
#define PAGE_SLOT 2
#define SECTOR 5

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

    /* 2. write page -> disk sector 5 */
    long rc = sc3(SYS_BLK_WRITE, BLK_SLOT, SECTOR, PAGE_SLOT);
    if (rc != 0) { sys_log(0x9B01); sys_exit(); }
    sys_log(0x9002);                         /* BLKWR_WROTE */

    /* 3. zero the page, then read disk sector 5 back into it */
    for (int i = 0; i < 512; i++) page[i] = 0;
    rc = sc3(SYS_BLK_READ, BLK_SLOT, SECTOR, PAGE_SLOT);
    if (rc != 0) { sys_log(0x9B02); sys_exit(); }

    /* 4. verify round-trip */
    if (tag_ok(page)) sys_log(0x9003);       /* BLKWR_ROUNDTRIP_OK */
    else sys_log(0x9B03);

    sys_exit();
    return 0;
}
