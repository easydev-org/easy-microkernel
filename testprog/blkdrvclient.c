/* Client for the ring-3 blk driver: read sector 0, verify the easyfs magic.
 * Holds ep60 SEND / ep61 RECV + the data page shared with the driver.
 * Cap slots (0=clock): 1=page, 2=ep60 SEND, 3=ep61 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define REQ_EP 60
#define REP_EP 61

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

static int magic_ok(volatile unsigned char *p) {
    return p[0]=='E'&&p[1]=='A'&&p[2]=='S'&&p[3]=='Y'&&p[4]=='F'&&p[5]=='S'&&p[6]=='0'&&p[7]=='1';
}

long _start(void) {
    sys_log(0xD101);                          /* BLKDRV_CLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0xDBAD); sys_exit(); }
    volatile unsigned char *p = (volatile unsigned char *)va;

    sc3(SYS_SEND, REQ_EP, 0, -1);             /* read sector 0 */
    long rc = sc1(SYS_RECV, REP_EP);
    if (rc == 0 && magic_ok(p)) sys_log(0xD102);  /* saw superblock magic */

    sc3(SYS_SEND, REQ_EP, -1, -1);            /* stop driver */
    sys_exit();
    return 0;
}
