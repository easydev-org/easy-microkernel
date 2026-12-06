/* Client for the disk-backed fs server: real `ls` + `cat`.
 *
 * 1. send(50, -2)  -> reply = file count; directory entries (name+len) in page.
 *    This is a REAL `ls`: names come from the on-disk file table via the server,
 *    not from strings compiled into the client.
 * 2. For each file i: send(50, i) -> reply = len; data + name in page; verify.
 *
 * Cap slots (0 = clock): 2 = shared page, 3 = ep50 SEND, 4 = ep51 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_PUTS 27

#define PAGE_SLOT 1
#define REQ_EP 50
#define REP_EP 51
#define NAME_OFF 1024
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

static const char *expect[3] = {
    "hello from easyos fs\n",
    "capability filesystem\n",
    "zero-copy data plane\n",
};
static const char *expect_name[3] = {
    "welcome.txt", "caps.txt", "zerocopy.txt",
};

static int streq_n(const volatile char *a, const char *b) {
    for (long i = 0;; i++) {
        if (a[i] != b[i]) return 0;
        if (b[i] == 0) return 1;
    }
}

static void print_name(const volatile char *n) {
    char buf[33];
    int i = 0;
    for (; i < 32 && n[i]; i++) buf[i] = n[i];
    buf[i] = 0;
    puts_(buf);
}

long _start(void) {
    sys_log(0x7401);                         /* FSDISK2_CLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x7BAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* --- ls: names come from the disk file table via the server --- */
    sc3(SYS_SEND, REQ_EP, -2, -1);
    long count = sc1(SYS_RECV, REP_EP);
    long name_ok = 0;
    puts_("easyos$ ls\n");
    for (long i = 0; i < count && i < 3; i++) {
        const volatile char *nm = (const volatile char *)(page + i * DIR_ENTRY);
        puts_("  ");
        print_name(nm);
        puts_("\n");
        if (streq_n(nm, expect_name[i])) name_ok++;
    }

    /* --- cat each file, verifying contents --- */
    long data_ok = 0;
    for (long i = 0; i < 3; i++) {
        sc3(SYS_SEND, REQ_EP, i, -1);
        long len = sc1(SYS_RECV, REP_EP);
        if (len > 0 && streq_n((const volatile char *)page, expect[i])) data_ok++;
    }
    sc3(SYS_SEND, REQ_EP, -1, -1);           /* stop server */

    /* Report: 0x7500 + (names matched)*10 + (data matched). Expect 0x7521. */
    sys_log(0x7500 + name_ok * 10 + data_ok);
    sys_exit();
    return 0;
}
