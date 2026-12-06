/* Phase1 test: init program. Spawns a child from an ELF image placed in its
 * data page (the kernel wrote the child ELF bytes there before starting us),
 * waits for it, and verifies the exit code == 42. Also tests yield + sleep.
 *
 * Cap slots (0=clock): 1 = page holding the child ELF image. */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SHARED_MAP 24
#define SYS_REGION_MAP 61
#define SYS_SPAWN 50
#define SYS_WAIT 51
#define SYS_YIELD 52
#define SYS_SLEEP 53

#define PAGE_SLOT 1

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc2(long n, long a, long b) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b) : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(long c) { sc1(SYS_EXIT, c); for (;;) {} }

long _start(void) {
    sys_log(0x9001);                          /* P1_INIT_UP */
    long va = sc1(SYS_REGION_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x9BAD); sys_exit(1); }

    /* The kernel left the child ELF in the page preceded by an 8-byte length. */
    unsigned long len = *(volatile unsigned long *)va;
    unsigned long img = va + 8;
    if (len == 0 || len > 70000) { sys_log(0x9B01); sys_exit(2); }

    long tid = sc2(SYS_SPAWN, img, (long)len);
    if (tid < 0) { sys_log(0x9B02); sys_exit(3); }
    sys_log(0x9002);                          /* P1_SPAWNED */

    sc1(SYS_YIELD, 0);                         /* exercise yield */
    sc1(SYS_SLEEP, 2);                          /* exercise sleep */

    long code = sc1(SYS_WAIT, tid);
    sys_log(0x9100 + (code & 0xff));           /* 0x912A if code==42 */
    sys_exit(0);
    return 0;
}
