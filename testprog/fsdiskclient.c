/* Client for the disk-backed fs server (ring 3).
 * Same protocol as before: send(50, id) -> recv(51, len) -> read shared page.
 * Reads all files, verifies contents, then sends -1 to tell the server to stop.
 *
 * Cap slots (0 = clock): 2 = shared page, 3 = ep50 SEND, 4 = ep51 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define REQ_EP 50
#define REP_EP 51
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
    for (long i = 0;; i++) {
        if (a[i] != b[i]) return 0;
        if (b[i] == 0) return 1;
    }
}

long _start(void) {
    sys_log(0x7101);                         /* FSDSK_CLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x7BAD); sys_exit(); }
    volatile char *page = (volatile char *)va;

    int ok = 0;
    for (int i = 0; i < N_REQ; i++) {
        sc3(SYS_SEND, REQ_EP, i, -1);
        long len = sc1(SYS_RECV, REP_EP);
        if (len > 0 && streq(page, expect[i])) ok++;
    }
    sc3(SYS_SEND, REQ_EP, -1, -1);           /* tell server to stop */
    sys_log(0x7100 + ok + 0x100);            /* 0x7200 + ok (expect 0x7203) */
    sys_exit();
    return 0;
}
