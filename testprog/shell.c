/* POSIX-shaped, capability-native shell (ring 3).
 *
 * It *looks* like a tiny shell (prompt, `ls`, `cat <n>`), but underneath it is
 * pure capability: it talks to the fs server over IPC endpoints it holds caps
 * for (req ep50 / rep ep51) and reads file bytes from a shared-page object it
 * has a cap to (slot 3). It has no POSIX, no libc, no paths — just caps.
 *
 * Cap slots (0 = clock): 1 unused, 2 = ep50 SEND, 3 = ep51 RECV, 4 = shared page
 * (this program is configured so SHM lives in slot 4). Actually we use:
 *   slot 1 = shared page, slot 2 = ep50 SEND, slot 3 = ep51 RECV
 * (matches the fs client layout), and the kernel grants them accordingly. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_PUTS 27

#define REQ_EP 50
#define REP_EP 51
#define SHM_SLOT 1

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

static const char *names[3] = { "welcome.txt", "caps.txt", "zerocopy.txt" };

/* cat file id: request via ep50, read length via ep51, then dump the shared page. */
static void cat(volatile char *page, int id, char *outbuf) {
    sc3(SYS_SEND, REQ_EP, id, -1);
    long len = sc1(SYS_RECV, REP_EP);
    long o = 0;
    const char *pre = "  ";
    outbuf[o++] = ' '; outbuf[o++] = ' ';
    /* copy shared page into a printable buffer bounded by len */
    for (long k = 0; k < len && k < 200; k++) outbuf[o++] = page[k];
    outbuf[o] = 0;
    puts_(outbuf);
}

long _start(void) {
    static char line[256];
    sys_log(0xE001);                         /* SHELL_START */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { puts_("shell: no data page cap\n"); sys_exit(); }
    volatile char *page = (volatile char *)va;

    puts_("easyos> \n");
    puts_("easyos> ls\n");                   /* `ls`: list the files */
    for (int i = 0; i < 3; i++) {
        puts_("  ");
        puts_(names[i]);
        puts_("\n");
    }

    puts_("easyos> cat 0\n");                /* `cat 0` */
    cat(page, 0, line);
    puts_("easyos> cat 1\n");                /* `cat 1` */
    cat(page, 1, line);
    puts_("easyos> cat 2\n");                /* `cat 2` */
    cat(page, 2, line);

    puts_("easyos> \n");
    sys_log(0xE002);                         /* SHELL_DONE */
    sys_exit();
    return 0;
}
