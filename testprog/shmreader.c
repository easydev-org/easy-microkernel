/* M12 shared-page reader (ring 3).
 * Waits for the writer's signal (recv endpoint 41), maps the shared page behind
 * cap slot 1, and reads the magic word the writer placed — the same physical
 * frame, zero-copy. Verifies it and logs the result. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define SHM_SLOT 1
#define SIG_EP 41
#define MAGIC 0x5348'4D31'0001UL

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

long _start(void) {
    sys_log(0xB001);                         /* READER_START */
    sc1(SYS_RECV, SIG_EP);                    /* block until writer signals */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va > 0) {
        volatile unsigned long *p = (volatile unsigned long *)va;
        if (p[0] == MAGIC && p[1] == 0x11223344UL)
            sys_log(0xB002);                 /* READER_SAW_MAGIC (zero-copy ok) */
        else
            sys_log(0xB003);                 /* READER_MISMATCH */
    } else {
        sys_log(0xBBAD);
    }
    sys_exit();
    return 0;
}
