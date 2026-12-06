/* M11: declarative topology apply from user space, two-phase atomic.
 *
 * Builds grant descriptors in its own memory and calls SYS_TOPO_APPLY. Verifies:
 *   1. applying a plan that grants self(ep30 SEND) adds exactly one cap,
 *   2. re-applying the same plan is idempotent (cap count unchanged),
 *   3. applying an empty plan (drop ep30) removes it,
 *   4. an infeasible plan (bogus task id) returns error and changes nothing.
 *
 * Self tid is passed as the 0xFFFF sentinel; the kernel substitutes CURRENT. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_CAP_COUNT 22
#define SYS_TOPO_APPLY 23

#define SELF 0xFFFFUL
#define RIGHTS_SEND 0x08
#define RIGHTS_GRANT 0x04
#define KIND_EP 0

static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long tag) {
    sc3(SYS_LOG, tag, 0, 0);
}
static void sys_exit(void) {
    sc3(SYS_EXIT, 0, 0, 0);
    for (;;) {}
}

/* One grant descriptor = 4 u64: tid, kind, id, rights. */
static unsigned long grant_self_ep30[4] = { SELF, KIND_EP, 30, RIGHTS_SEND | RIGHTS_GRANT };
/* rights=0 means "no authority": reconcile drops ep30 for self. */
static unsigned long drop_self_ep30[4] = { SELF, KIND_EP, 30, 0 };

static long topo_apply(unsigned long *descs, long n) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_TOPO_APPLY),
                     "D"(descs), "S"(n) : "memory", "rcx", "r11");
    return r;
}

long _start(void) {
    sys_log(0x9001);                          /* TOPO_CLIENT_START */
    long c0 = sc3(SYS_CAP_COUNT, 0, 0, 0);

    /* 1. grant self ep30 SEND */
    long rc = topo_apply(grant_self_ep30, 1);
    long c1 = sc3(SYS_CAP_COUNT, 0, 0, 0);
    if (rc == 0 && c1 == c0 + 1)
        sys_log(0x9002);                      /* TOPO_APPLIED */

    /* 2. idempotent re-apply */
    long rc2 = topo_apply(grant_self_ep30, 1);
    long c2 = sc3(SYS_CAP_COUNT, 0, 0, 0);
    if (rc2 == 0 && c2 == c1)
        sys_log(0x9003);                      /* TOPO_IDEMPOTENT */

    /* 3. drop it: explicit no-authority grant removes ep30 */
    long rc3 = topo_apply(drop_self_ep30, 1);
    long c3 = sc3(SYS_CAP_COUNT, 0, 0, 0);
    if (rc3 == 0 && c3 == c0)
        sys_log(0x9004);                      /* TOPO_DROPPED */

    /* 4. infeasible plan: bogus task id (999) must be rejected, no change */
    static unsigned long bad[4] = { 999, KIND_EP, 31, RIGHTS_SEND };
    long rc4 = topo_apply(bad, 1);
    long c4 = sc3(SYS_CAP_COUNT, 0, 0, 0);
    if (rc4 != 0 && c4 == c0)
        sys_log(0x9005);                      /* TOPO_REJECTED_ATOMICALLY */

    sys_exit();
    return 0;
}
