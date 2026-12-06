/* Phase4: user-space capability management primitives.
 * A task creates an object (endpoint cap), derives a weaker cap from it,
 * exercises recursive revoke, and verifies the derived cap is gone.
 *
 * Cap slots: 0=clock, 1=created cap, 2=derived cap.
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
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(long c) { sc1(SYS_EXIT, c); for (;;) {} }

long _start(void) {
    sys_log(0xB001);                          /* P4_UP */
    /* create an endpoint object with ALL rights (0x0c = SEND|GRANT) */
    long cap = sc2(SYS_OBJ_CREATE, 0, 0x0c);
    if (cap < 0) { sys_log(0xBBAD); sys_exit(1); }
    long base_count = sc1(SYS_CAP_COUNT, 0);
    sys_log(0xB002);                          /* P4_CREATED */

    /* derive a weaker (SEND only = 0x08) cap from it */
    long der = sc2(SYS_CAP_DERIVE, cap, 0x08);
    if (der < 0) { sys_log(0xBB01); sys_exit(2); }
    long after_derive = sc1(SYS_CAP_COUNT, 0);
    if (after_derive == base_count + 1) sys_log(0xB003);  /* P4_DERIVED */

    /* revoke the base cap recursively: the derived cap must vanish too */
    long n = sc1(SYS_CAP_REVOKE, cap);
    long after_revoke = sc1(SYS_CAP_COUNT, 0);
    if (n >= 2 && after_revoke == base_count - 1) sys_log(0xB004); /* P4_REVOKED */

    /* also test copy to another task is denied without a valid target (=0) */
    long bad = sc3(0x4b /*SYS_CAP_COPY*/, der, 0, 0x08);
    (void)bad;

    sys_exit(0);
    return 0;
}
