/* Minimal POSIX-compatible file server (ring 3, capability-based).
 *
 * This is the "POSIX server" layer: a user-space service that owns a tiny
 * ramfs and exposes a POSIX-shaped API (open/read/write/close) over capability
 * IPC — exactly the microkernel pattern (MINIX/Hurd): the kernel stays free of
 * POSIX; a server provides it.
 *
 * Protocol (control via endpoint 90, data via one shared page in slot 1):
 *   request  (client -> server, send on ep90): word = op | (fd<<8) | (off<<16)
 *   response (server -> client, send on ep91): word = result
 *   data     : the shared page holds the file bytes for read/write.
 *
 * ops: 1=OPEN(name_id) -> fd(0..F-1) or 0xFFFF  2=CLOSE(fd)
 *      3=READ(fd,off,len) -> n       4=WRITE(fd,off,len) -> n
 *      5=SIZE(fd) -> len
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define REQ_EP 90
#define REP_EP 91
#define SHM_SLOT 1

#define MAXF 4
#define FSZ 4096
static char files[MAXF][FSZ];
static int  flen[MAXF];
static int  fopen_[MAXF];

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

static void init_files(void) {
    const char *src[3] = { "hello posix\n", "capability fs\n", "zero copy!\n" };
    for (int i = 0; i < 3; i++) {
        int n = 0; while (src[i][n]) { files[i][n] = src[i][n]; n++; }
        flen[i] = n; fopen_[i] = 0;
    }
}

long _start(void) {
    sys_log(0x9101);                       /* POSIX_SERVER_UP */
    init_files();
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sys_log(0x91BAD); sys_exit(); }
    volatile char *page = (volatile char *)va;

    long served = 0;
    for (;;) {
        long req = sc1(SYS_RECV, REQ_EP);
        long op = req & 0xFF, fd = (req >> 8) & 0xFF, off = (req >> 16) & 0xFFFF;
        if (op == 0) {                     /* STOP: client is done */
            sc3(SYS_SEND, REP_EP, 0, -1);
            break;
        }
        long res = 0;
        if (op == 1) {                     /* OPEN(name_id) */
            res = (fd < MAXF) ? fd : 0xFFFF;
            if (fd < MAXF) fopen_[fd] = 1;
        } else if (op == 2) {              /* CLOSE */
            res = 0;
        } else if (op == 3) {              /* READ -> copy file bytes into shm */
            long n = 0;
            if (fd < MAXF && off < flen[fd]) {
                n = flen[fd] - off; if (n > 256) n = 256;
                for (long k = 0; k < n; k++) page[k] = files[fd][off + k];
            }
            res = n;
        } else if (op == 4) {              /* WRITE <- take bytes from shm */
            long n = 0;
            if (fd < MAXF) {
                n = flen[fd] - off; if (n < 0) n = 0; if (n > 256) n = 256;
                for (long k = 0; k < n; k++) files[fd][off + k] = page[k];
            }
            res = n;
        } else if (op == 5) {              /* SIZE */
            res = (fd < MAXF) ? flen[fd] : 0;
        } else if (op == 6) {              /* READFILE(id) -> whole file into shm */
            long n = (fd < MAXF) ? flen[fd] : 0;
            if (n > 256) n = 256;
            for (long k = 0; k < n; k++) page[k] = files[fd][k];
            res = n;
        }
        sc3(SYS_SEND, REP_EP, res, -1);
        served++;
    }
    (void)served;
    sys_log(0x9102);                       /* POSIX_SERVER_DONE */
    sys_exit();
}