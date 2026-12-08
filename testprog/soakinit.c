/* Soak test: repeatedly spawn a child from the ELF in the shared region, wait for
 * it, verify exit code 42, then loop. This stresses the kernel's task-table
 * alloc/reclaim, per-task address-space create/free, and cap teardown — i.e. it
 * checks for leaks / corruption over many task lifecycles.
 *
 * Cap slots (0=clock): 1 = region holding [u64 len][child ELF bytes].
 * Exits 0x9501 if all SPAWN_ROUNDS succeeded, else 0x95xx with the failing round.
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_REGION_MAP 61
#define SYS_SPAWN 50
#define SYS_WAIT 51

#define PAGE_SLOT 1
#define SPAWN_ROUNDS 40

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
static void sys_exit(long c) { sc1(SYS_EXIT, c); for (;;) {} }

long _start(void) {
    sc1(SYS_LOG, 0x9500);                     /* SOAK_UP */
    long va = sc1(SYS_REGION_MAP, PAGE_SLOT);
    if (va <= 0) sys_exit(0x95B0);
    unsigned long len = *(volatile unsigned long *)va;
    unsigned long img = va + 8;
    if (len == 0 || len > 70000) sys_exit(0x95B1);

    for (int r = 0; r < SPAWN_ROUNDS; r++) {
        long tid = sc2(SYS_SPAWN, img, (long)len);
        if (tid < 0) sys_exit(0x9500 + (r & 0xFF));
        long code = sc1(SYS_WAIT, tid);
        if (code != 42) sys_exit(0x9580 + (r & 0x3F));
    }
    sc1(SYS_LOG, 0x9501);                     /* SOAK_OK */
    sys_exit(0x9501);
    for (;;) {}
}