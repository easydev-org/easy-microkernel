/* Console server (ring 3). Owns the console *policy*: multiple clients send
 * strings over capability IPC (endpoint 92), the server serializes and emits
 * them via the minimal kernel primitive SYS_CONSOLE_PUT (one byte). This keeps
 * buffering/policy in user space; the kernel keeps only the arch putchar.
 *
 * Protocol: client send(92, ptr_to_string_in_shared_page, len). The server reads
 * the shared page (slot 1) and writes those bytes out.
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_CONSOLE_PUT 28   /* (char) -> writes one byte to console */

#define CON_EP 92
#define SHM_SLOT 1

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

long _start(void) {
    sc1(SYS_LOG, 0x9201);                  /* CONSOLE_UP */
    long va = sc1(SYS_SHARED_MAP, SHM_SLOT);
    if (va <= 0) { sc1(SYS_LOG, 0x92BAD); sys_exit(); }
    volatile char *page = (volatile char *)va;

    for (;;) {
        long len = sc1(SYS_RECV, CON_EP);  /* blocks for a client string */
        if (len == 0) break;               /* STOP */
        if (len < 0 || len > 4096) continue;
        for (long k = 0; k < len; k++) sc1(SYS_CONSOLE_PUT, page[k]);
    }
    sc1(SYS_LOG, 0x9202);                  /* CONSOLE_DONE */
    sys_exit();
}