/* Mount client (ring 3): receives a COMPLETE fs handle in one IPC message.
 *
 * At spawn it holds ONLY mount-server access (ep70 SEND / ep71 RECV). It asks
 * the mount server for a filesystem; the server transfers three capabilities in
 * one message: the data page, an ep50 SEND cap, and an ep51 RECV cap. The client
 * then locates each via SYS_CAP_FIND by kind, maps the page, and talks DIRECTLY
 * to the easyfs server it just gained access to — proving a multi-capability
 * "handle" can be transferred dynamically.
 *
 * Cap slots (0=clock): 1=ep70 SEND, 2=ep71 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_PUTS 27
#define SYS_CAP_FIND 32

#define REQ_EP 70
#define REP_EP 71
#define DIR_ENTRY 40

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc2(long n, long a, long b) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b) : "memory", "rcx", "r11");
    return r;
}
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void puts_(const char *s) { sc1(SYS_PUTS, (long)s); }
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

static int name_is(const volatile char *n, const char *w) {
    for (long i = 0;; i++) { if (n[i] != w[i]) return 0; if (w[i] == 0) return 1; }
}
static void print_name(const volatile char *n) {
    char b[33]; int i = 0;
    for (; i < 32 && n[i]; i++) b[i] = n[i];
    b[i] = 0; puts_(b);
}

long _start(void) {
    sys_log(0x8401);                         /* MOUNTCLIENT2_UP */

    /* Ask the mount server for a filesystem handle. */
    sc3(SYS_SEND, REQ_EP, 0, -1);
    long word = sc1(SYS_RECV, REP_EP);       /* receives 3 caps attached */

    /* Locate the received capabilities by kind. */
    long page_slot = sc2(SYS_CAP_FIND, 1, -1L);  /* tag=sharedpage(1), id=any(-1) */
    if (page_slot < 0) { sys_log(0x83BAD); sys_exit(); }
    long va = sc1(SYS_SHARED_MAP, page_slot);
    if (va <= 0) { sys_log(0x83B2); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* Now talk DIRECTLY to the easyfs server through the transferred endpoint
     * caps. The kernel routes by endpoint id (50/51), which we now hold. */
    sc3(SYS_SEND, 50, -2, -1);               /* ls over the gained ep50 SEND cap */
    long cnt = sc1(SYS_RECV, 51);            /* reply over the gained ep51 RECV cap */

    puts_("mounted fs handle, ls:\n");
    long ok = 0;
    for (long i = 0; i < cnt && i < 3; i++) {
        const volatile char *nm = (const volatile char *)(page + i*DIR_ENTRY);
        puts_("  "); print_name(nm); puts_("\n");
        if (i == 0 && name_is(nm, "welcome.txt")) ok++;
    }
    sc3(SYS_SEND, 50, -1, -1);               /* stop easyfs server */
    sc3(SYS_SEND, REQ_EP, -1, -1);           /* stop mount server */

    sys_log(0x8400 + (ok ? 1 : 0));          /* 0x8301 = got handle + saw file */
    sys_log(0x8402);                         /* MOUNTCLIENT2_DONE */
    sys_exit();
    return 0;
}
