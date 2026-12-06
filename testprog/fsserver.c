/* M13 filesystem resource server (ring 3).
 *
 * A tiny read-only ramdisk. Protocol (all authorization via capabilities):
 *   request  : client -> send(50, file_id, no cap)
 *   response : server -> send(51, length,  no cap)
 *   payload  : written into a SHARED PAGE that both sides have mapped (slot 1)
 *
 * No file *data* crosses IPC — only the request id and the returned length do.
 * The bytes live in the shared physical frame.
 *
 * Cap slots (0 = clock): 1 = shared page (RW), 2 = ep50 RECV, 3 = ep51 SEND. */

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

/* Ramdisk: three files, each a NUL-terminated string. */
static const char *files[N_REQ] = {
    "hello from easyos fs\n",
    "capability filesystem\n",
    "zero-copy data plane\n",
};

static long slen(const char *s) { long n = 0; while (s[n]) n++; return n; }

long _start(void) {
    sys_log(0xC001);                         /* FS_SERVER_UP */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sys_log(0xCBAD); sys_exit(); }
    volatile char *page = (volatile char *)va;

    for (int i = 0; i < N_REQ; i++) {
        long id = sc1(SYS_RECV, REQ_EP);      /* block for a client request */
        if (id < 0 || id >= N_REQ) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        const char *src = files[id];
        long len = slen(src);
        for (long k = 0; k < len; k++) page[k] = src[k];   /* write shared frame */
        page[len] = 0;
        sc3(SYS_SEND, REP_EP, len, -1);        /* reply length (no cap) */
    }
    sys_log(0xC002);                          /* FS_SERVER_DONE */
    sys_exit();
    return 0;
}
