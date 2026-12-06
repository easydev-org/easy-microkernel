/* Capability-native shell with write commands (ring 3).
 *
 * Scripted session demonstrating `ls`, `touch`, `echo >`, `cat` over a writable
 * easyfs server. Everything goes through capabilities: the shell holds the fs
 * request/reply endpoint caps + the shared data page cap. No POSIX, no libc.
 *
 * Underlying fs protocol (writable easyfs):
 *   >=0 cat  -2 ls  -3 mount  -4 create-begin  -5 write-data  -1 stop
 *
 * Cap slots (0=clock): 1=page, 2=ep50 SEND, 3=ep51 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_PUTS 27

#define PAGE_SLOT 1
#define REQ_EP 50
#define REP_EP 51
#define DIR_ENTRY 40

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
static void puts_(const char *s) { sc1(SYS_PUTS, (long)s); }
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }
static long slen(const char *s) { long n = 0; while (s[n]) n++; return n; }
static void wr64(unsigned char *p, unsigned long v) {
    for (int i = 0; i < 8; i++) { p[i] = (unsigned char)(v & 0xff); v >>= 8; }
}
static void print_name(const volatile char *n) {
    char b[33]; int i = 0;
    for (; i < 32 && n[i]; i++) b[i] = n[i];
    b[i] = 0; puts_(b);
}

/* ls: print the directory; returns file count. */
static long do_ls(volatile unsigned char *page) {
    sc3(SYS_SEND, REQ_EP, -2, -1);
    long cnt = sc1(SYS_RECV, REP_EP);
    for (long i = 0; i < cnt; i++) {
        puts_("  ");
        print_name((const volatile char*)(page + i*DIR_ENTRY));
        puts_("\n");
    }
    return cnt;
}

/* touch+write: create name with body; returns new id or -1. */
static long do_create(volatile unsigned char *page, const char *name, const char *body) {
    long blen = slen(body);
    for (int i = 0; i < 512; i++) page[i] = 0;
    for (int i = 0; name[i] && i < 32; i++) page[i] = (unsigned char)name[i];
    wr64((unsigned char*)(page + 32), (unsigned long)blen);
    sc3(SYS_SEND, REQ_EP, -4, -1);
    long idp1 = sc1(SYS_RECV, REP_EP);
    if (idp1 <= 0) return -1;
    long id = idp1 - 1;
    for (int i = 0; i < 512; i++) page[i] = 0;
    for (long i = 0; i < blen; i++) page[i] = (unsigned char)body[i];
    sc3(SYS_SEND, REQ_EP, -5, -1);
    if (sc1(SYS_RECV, REP_EP) != 0) return -1;
    return id;
}

long _start(void) {
    sys_log(0xE001);
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { puts_("shell: no data page cap\n"); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;
    long ok = 0;

    puts_("easyos> ls\n");
    long n0 = do_ls(page);

    puts_("easyos> touch notes.txt\n");
    long id = do_create(page, "notes.txt", "hello from easyos shell\n");
    if (id >= 0) ok++;

    puts_("easyos> ls\n");
    long n1 = do_ls(page);
    if (n1 == n0 + 1) ok++;

    puts_("easyos> cat notes.txt\n");
    sc3(SYS_SEND, REQ_EP, id, -1);
    long len = sc1(SYS_RECV, REP_EP);
    if (len > 0) { puts_("  "); puts_((const char*)page); puts_("\n"); ok++; }

    sc3(SYS_SEND, REQ_EP, -1, -1);           /* stop fs server */

    /* Report: 0xE200 + ok. Expect 0xE203. */
    sys_log(0xE200 + ok);
    sys_log(0xE002);
    sys_exit();
    return 0;
}
