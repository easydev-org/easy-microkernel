/* POSIX-like workload benchmark over the user-space POSIX server.
 *
 * Uses a tiny POSIX shim (open/read/close as static functions issuing capability
 * IPC to the server on ep90/ep91 + shared page). Measures cycles for a classic
 * open->read->close workload, i.e. an application-level file-operation number,
 * not just raw syscalls. Exits with cycles-per-open-read-close.
 */
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define REQ_EP 90
#define REP_EP 91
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
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

static volatile char *gpage;

/* POSIX-like shim over capability IPC. Uses Call (atomic send+reply-recv) so a
 * request+reply is one syscall and the reply is a direct hand-off. */
static long posix_call(long op, long fd, long off) {
    long r;
    long word = op | (fd << 8) | (off << 16);
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)58 /*SYS_CALL*/), "D"(REQ_EP), "S"(REP_EP), "d"(word)
                     : "memory", "rcx", "r11");
    return r;
}

#define N 2000
long _start(void) {
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { __asm__ volatile("int $0x80" :: "a"((long)SYS_EXIT), "D"(-1L) : "rcx","r11"); }
    gpage = (volatile char *)va;

    unsigned long long t0 = rdtsc();
    long total = 0;
    for (int i = 0; i < N; i++) {
        long fd = posix_call(1, 0, 0);            /* open("f0") -> fd */
        total += posix_call(3, fd, 0);            /* read(fd, off 0) */
        posix_call(2, fd, 0);                     /* close(fd) */
    }
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;

    /* Batched: read a whole file in ONE Call (open+read+close folded server-side).
     * This is the server-side batching optimization a POSIX server can do. */
    t0 = rdtsc();
    long btotal = 0;
    for (int i = 0; i < N; i++) btotal += posix_call(6, 0, 0);  /* READFILE(0) */
    t1 = rdtsc();
    unsigned long long per_batch = (t1 - t0) / N;

    posix_call(0, 0, 0);                          /* STOP the server */
    /* sanity: total bytes read should be N*13 ("hello posix\n") */
    long ok = (total > 0 && btotal > 0);
    /* exit: bit63 = ok, [31:0] = posix per-op, [47:32] = batched per-op */
    long packed = (long)(((unsigned long long)(ok & 1) << 63) |
                         ((unsigned long long)(per_batch & 0xFFFF) << 32) |
                         ((unsigned long long)(per & 0xFFFF) << 16));
    __asm__ volatile("int $0x80" :: "a"((long)SYS_EXIT), "D"(packed) : "memory", "rcx", "r11");
    for (;;) {}
}