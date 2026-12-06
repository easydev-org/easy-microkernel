/* In-memory filesystem server (ring 3) — the SECOND fs backend, coexisting with
 * the disk-backed easyfs server. Implements the same IPC protocol, so any client
 * can talk to it identically; only the capability set decides which fs it sees.
 *
 * Protocol (ep50/ep51, shared page slot 2):
 *   req >= 0 : cat -> reply=length, page[0..]=data, page[1024..]=name
 *   req -2   : ls  -> reply=count, page[i*40..]=name[32]+len
 *   req -3   : mount -> page[0..]="memfs", reply=1
 *   req -1   : stop
 *
 * No Block cap needed — this fs lives entirely in the server's memory.
 * Cap slots (0=clock): 2=shared page, 3=ep50 RECV, 4=ep51 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define REQ_EP 52
#define REP_EP 53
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
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

static void wr64(unsigned char *p, unsigned long v) {
    for (int i = 0; i < 8; i++) { p[i] = (unsigned char)(v & 0xff); v >>= 8; }
}
static long slen(const char *s) { long n = 0; while (s[n]) n++; return n; }

/* A different, tiny in-memory fs. */
static const char *names[2] = { "motd", "version" };
static const char *data_[2] = { "welcome to memfs\n", "easyos memfs v1\n" };
#define COUNT 2

long _start(void) {
    sys_log(0x6001);                         /* MEMFS_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x6BAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    for (;;) {
        long req = sc1(SYS_RECV, REQ_EP);
        if (req == -1) break;
        if (req == -2) {                     /* ls */
            for (int i = 0; i < COUNT; i++) {
                unsigned char *d = (unsigned char*)(page + i*DIR_ENTRY);
                const char *nm = names[i];
                int k = 0;
                for (; nm[k]; k++) d[k] = (unsigned char)nm[k];
                for (; k < 32; k++) d[k] = 0;
                wr64(d + 32, slen(data_[i]));
            }
            sc3(SYS_SEND, REP_EP, COUNT, -1);
            continue;
        }
        if (req == -3) {                     /* mount: report fs type */
            const char *nm = "memfs";
            int k = 0;
            for (; nm[k]; k++) page[k] = (unsigned char)nm[k];
            page[k] = 0;
            wr64((unsigned char*)(page + 16), COUNT);
            sc3(SYS_SEND, REP_EP, 1, -1);
            continue;
        }
        if (req < 0 || req >= COUNT) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        const char *src = data_[req];
        long len = slen(src);
        for (long k = 0; k < len; k++) page[k] = (unsigned char)src[k];
        page[len] = 0;
        const char *nm = names[req];
        int k = 0;
        for (; nm[k]; k++) page[NAME_OFF + k] = (unsigned char)nm[k];
        for (; k < 32; k++) page[NAME_OFF + k] = 0;
        sc3(SYS_SEND, REP_EP, len, -1);
    }
    sys_log(0x6002);                         /* MEMFS_DONE */
    sys_exit();
    return 0;
}
