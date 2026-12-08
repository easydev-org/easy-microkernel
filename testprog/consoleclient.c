/* Console client: sends a string to the ring-3 console server over capability
 * IPC. The bytes go through the shared page (slot 1); the server emits them via
 * the kernel's one-byte primitive. Proves console I/O policy is in user space. */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_SHARED_MAP 24

#define CON_EP 92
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

static long slen(const char *s) { long n = 0; while (s[n]) n++; return n; }

long _start(void) {
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sc1(SYS_EXIT, 1); for (;;) {} }
    volatile char *page = (volatile char *)va;
    const char *msg = "[console-server] hello from ring-3 client\n";
    long len = slen(msg);
    for (long k = 0; k < len; k++) page[k] = msg[k];
    sc3(SYS_SEND, CON_EP, len, -1);        /* ask server to print len bytes */
    sc1(SYS_LOG, 0x9301);                  /* CONSOLE_CLIENT_OK */
    sc3(SYS_SEND, CON_EP, 0, -1);          /* STOP server */
    sc1(SYS_EXIT, 0);
    for (;;) {}
}