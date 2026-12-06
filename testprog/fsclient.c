/* M13 filesystem client (ring 3).
 *
 * Asks the fs server for all three files; for each, reads the payload from the
 * SAME shared page (slot 1) that the server wrote into, and verifies it against
 * the expected string. Logs how many files matched. File data never crossed IPC.
 *
 * Cap slots (0 = clock): 1 = shared page (RW), 2 = ep50 SEND, 3 = ep51 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define REQ_EP 50
#define REP_EP 51
#define SHM_SLOT 1
#define N_REQ 3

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

static const char *expect[N_REQ] = {
    "hello from easyos fs\n",
    "capability filesystem\n",
    "zero-copy data plane\n",
};

static int streq(const volatile char *a, const char *b) {
    long i = 0;
    for (;; i++) {
        if (a[i] != b[i]) return 0;
        if (b[i] == 0) return 1;
    }
}

long _start(void) {
    sys_log(0xD001);                         /* FS_CLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sys_log(0xDBAD); sys_exit(); }
    volatile char *page = (volatile char *)va;

    int ok = 0;
    for (int i = 0; i < N_REQ; i++) {
        sc3(SYS_SEND, REQ_EP, i, -1);        /* request file i */
        long len = sc1(SYS_RECV, REP_EP);    /* reply length */
        if (len > 0 && streq(page, expect[i])) ok++;
    }
    sys_log(0xD100 + ok);                    /* 0xD100 + matched count (expect 3) */
    sys_exit();
    return 0;
}
