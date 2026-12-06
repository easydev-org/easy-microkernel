/* M12 shared-page writer (ring 3).
 * Maps the shared page behind cap in slot 1, writes a magic word into it, then
 * signals the reader over endpoint 40 and exits. No data crosses IPC — only the
 * shared physical frame is written. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_SHARED_MAP 24

#define SHM_SLOT 1
#define SIG_EP 41
#define MAGIC 0x5348'4D31'0001UL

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

long _start(void) {
    sys_log(0xA001);                         /* WRITER_START */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va > 0) {
        volatile unsigned long *p = (volatile unsigned long *)va;
        p[0] = MAGIC;                        /* write into the shared frame */
        p[1] = 0x11223344;
        sys_log(0xA002);                     /* WRITER_WROTE */
    } else {
        sys_log(0xABAD);
    }
    /* signal reader (send end, no cap transfer) */
    sc3(SYS_SEND, SIG_EP, 1, -1);
    sys_exit();
    return 0;
}
