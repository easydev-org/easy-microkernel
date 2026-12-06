/* Declarative capability topology — in USER SPACE.
 *
 * Demonstrates that the kernel only provides primitives (obj create, cap derive,
 * cap revoke, cap count) and that a userspace config service can compose them to
 * implement a declarative reconcile with "only change what changed":
 *
 *   desired plan v1: have N caps of ep-object X
 *   reconcile(v1): create/keep caps to match
 *   reconcile(v1) again: no change (idempotent)
 *   reconcile(v2 drops to fewer): revoke the extras
 *
 * We model "topology" as the count of held endpoint caps derived from a root.
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_OBJ_CREATE 20
#define SYS_CAP_DERIVE 73
#define SYS_CAP_REVOKE 74
#define SYS_CAP_COUNT 22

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

static long root;      /* root cap all derived caps come from */
static long derived[8];
static int  nderived;

/* Reconcile: ensure exactly `want` derived caps exist (diff -> mint/revoke only
 * the difference). */
static int reconcile(int want) {
    int minted = 0, revoked = 0, unchanged = 0;
    if (want < nderived) {
        for (int i = want; i < nderived; i++) {
            if (sc1(SYS_CAP_REVOKE, derived[i]) >= 0) revoked++;
        }
        nderived = want;
    } else {
        for (int i = nderived; i < want; i++) {
            long c = sc2(SYS_CAP_DERIVE, root, 0x08 /*SEND*/);
            if (c < 0) return -1;
            derived[i] = c;
            minted++;
        }
        unchanged = nderived;
        nderived = want;
    }
    sys_log(0xD000 + minted * 100 + revoked * 10 + (unchanged ? 1 : 0));
    return 0;
}

long _start(void) {
    sys_log(0xD0F0);                       /* TOPO_UP */
    root = sc2(SYS_OBJ_CREATE, 0, 0x0c);   /* endpoint, SEND|GRANT */
    if (root < 0) { sys_log(0xDBAD); sys_exit(1); }
    long base = sc1(SYS_CAP_COUNT, 0);

    reconcile(3);                           /* v1: create 3 -> minted=3 */
    if (sc1(SYS_CAP_COUNT, 0) == base + 3) sys_log(0xD101); /* V1_APPLIED */
    reconcile(3);                           /* idempotent -> no mint/revoke */
    if (sc1(SYS_CAP_COUNT, 0) == base + 3) sys_log(0xD102); /* IDEMPOTENT */
    reconcile(1);                           /* v2: drop to 1 -> revoke 2 */
    if (sc1(SYS_CAP_COUNT, 0) == base + 1) sys_log(0xD103); /* V2_REDUCED */

    sys_exit(0);
    return 0;
}
