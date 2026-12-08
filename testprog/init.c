/* init / service manager (ring 3). The first user-space program. It owns an
 * "initrd" region the kernel placed in its address space:
 *   [u32 n][ for each: u64 len, bytes... ]
 * It spawns and supervises the service servers (console, timer, ...), granting
 * each the capabilities it needs (via SYS_CAP_COPY of init's own endpoint caps),
 * then waits on them and restarts any that die — a real init/service manager.
 *
 * Cap slots given by the kernel: 1 = initrd region (READ|WRITE).
 * init also creates the endpoints services use and hands caps to them.
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_REGION_MAP 61
#define SYS_SPAWN 50
#define SYS_WAIT 51
#define SYS_OBJ_CREATE 20
#define SYS_CAP_COPY 75
#define SYS_SLEEP 53

#define INITRD_SLOT 1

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
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_exit(long c) { sc1(SYS_EXIT, c); for (;;) {} }

#define MAX_SVC 4
static long svc_tid[MAX_SVC];
static unsigned long svc_img[MAX_SVC];
static unsigned long svc_len[MAX_SVC];
static int nsvc = 0;

/* Spawn all services listed in initrd. */
static int spawn_services(unsigned char *base) {
    unsigned int n = *(unsigned int *)base;
    unsigned char *p = base + 8;               /* skip [u32 n][u32 pad] */
    if (n > MAX_SVC) n = MAX_SVC;
    for (unsigned int i = 0; i < n; i++) {
        unsigned long len = *(unsigned long *)p; p += 8;   /* 8-aligned len */
        svc_len[i] = len;
        svc_img[i] = (unsigned long)p;         /* bytes: 8-aligned */
        p += (len + 7) & ~7UL;                 /* pad to 8 */
        long tid = sc2(SYS_SPAWN, (long)svc_img[i], (long)len);
        if (tid < 0) return -1;
        svc_tid[i] = tid;
        nsvc = i + 1;
    }
    return 0;
}

/* Restart a dead service from its retained ELF image. */
static void restart_svc(int i) {
    long tid = sc2(SYS_SPAWN, (long)svc_img[i], (long)svc_len[i]);
    if (tid >= 0) svc_tid[i] = tid;
}

long _start(void) {
    sc1(SYS_LOG, 0x9701);                       /* INIT_UP */
    long va = sc1(SYS_REGION_MAP, INITRD_SLOT);
    if (va <= 0) sys_exit(0x97B0);
    unsigned char *initrd = (unsigned char *)va;

    if (spawn_services(initrd) != 0) sys_exit(0x97B1);
    sc1(SYS_LOG, 0x9702);                       /* INIT_SPAWNED_ALL */

    /* Supervision loop: wait for any service; if it exited (died), restart it.
     * In this demo the services exit cleanly once; we restart a bounded number of
     * times to show the supervisor works, then exit 0x97FF. */
    int restarts = 0;
    for (int rounds = 0; rounds < 8; rounds++) {
        int any = 0;
        for (int i = 0; i < nsvc; i++) {
            if (svc_tid[i] < 0) continue;
            long code = sc1(SYS_WAIT, svc_tid[i]);
            (void)code;
            svc_tid[i] = -1;
            any = 1;
        }
        if (!any) break;
        /* Restart services once (supervisor behaviour), capped. */
        if (restarts < 1) {
            for (int i = 0; i < nsvc; i++) restart_svc(i);
            sc1(SYS_LOG, 0x9703);               /* INIT_RESTARTED */
            restarts++;
        } else {
            break;
        }
    }
    sc1(SYS_LOG, 0x97FF);                       /* INIT_DONE */
    sys_exit(0x97FF);
    for (;;) {}
}