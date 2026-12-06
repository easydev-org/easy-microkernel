/* Dynamic mount client (ring 3).
 *
 * This client does NOT hold any data-page capability at spawn. At runtime it
 * asks a mount server for a resource; the server TRANSFERS a SharedPage
 * capability over IPC. The client locates the newly-received cap slot
 * (SYS_CAP_LAST), maps it, writes a marker, reads it back, and reports.
 *
 * This is dynamic mount by capability transfer: the resource arrives as a
 * capability mid-run, not wired in at spawn.
 *
 * Cap slots (0=clock): 2=ep70 SEND, 3=ep71 RECV. (No page cap up front!) */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_CAP_LAST 33

#define REQ_EP 70
#define REP_EP 71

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
    sys_log(0x8101);                         /* MOUNTCLIENT_UP */

    /* Ask the mount server for the resource. */
    sc3(SYS_SEND, REQ_EP, 0, -1);
    long word = sc1(SYS_RECV, REP_EP);       /* server replies + transfers a page cap */

    /* Find the slot of the capability we just received. */
    long slot = sc1(SYS_CAP_LAST, 0);
    if (slot < 0) { sys_log(0x81BAD); sys_exit(); }

    /* Map that dynamically-acquired page and prove we can use it. */
    long va = sc1(SYS_SHARED_MAP, slot);
    if (va <= 0) { sys_log(0x81B2); sys_exit(); }
    volatile unsigned long *p = (volatile unsigned long *)va;
    p[0] = 0xD1A10000UL | (unsigned long)(word & 0xFFFF);
    if (p[0] == (0xD1A10000UL | (unsigned long)(word & 0xFFFF)))
        sys_log(0x81A0);                     /* MOUNTED_AND_USABLE */
    else
        sys_log(0x81A1);                     /* READBACK_MISMATCH */

    sc3(SYS_SEND, REQ_EP, -1, -1);           /* stop server */
    sys_log(0x8102);                         /* MOUNTCLIENT_DONE */
    sys_exit();
    return 0;
}
