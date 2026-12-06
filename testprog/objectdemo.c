/* M8 object lifecycle demo (ring 3).
 *
 * 1. create an endpoint object  -> a capability to it lands in our table
 * 2. report our cap count
 * 3. destroy the object         -> the kernel revokes every cap to it
 * 4. report our cap count again -> must have dropped by one
 *
 * This exercises first-class kernel objects + object-triggered revocation
 * entirely from user space, through syscalls. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_OBJ_CREATE 20
#define SYS_OBJ_DESTROY 21
#define SYS_CAP_COUNT 22

#define RIGHTS_SEND 0x08
#define RIGHTS_GRANT 0x04

static inline long sc(long n, long a, long b) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long tag) {
    sc(SYS_LOG, tag, 0);
}
static void sys_exit(void) {
    sc(SYS_EXIT, 0, 0);
    for (;;) {}
}

long _start(void) {
    sys_log(0x8001);                          /* OBJ_DEMO_START */

    long before = sc(SYS_CAP_COUNT, 0, 0);

    /* create an endpoint object with SEND|GRANT rights */
    long slot = sc(SYS_OBJ_CREATE, 0, RIGHTS_SEND | RIGHTS_GRANT);
    if (slot < 0) { sys_log(0x8BAD); sys_exit(); }

    long after_create = sc(SYS_CAP_COUNT, 0, 0);
    if (after_create == before + 1)
        sys_log(0x8002);                      /* OBJ_CREATED */

    /* destroy the object referenced by our new cap: pass the object id, which
     * for a freshly created endpoint is embedded in the capability. The kernel
     * also accepts destroying by looking it up; here we destroy via the id that
     * the cap encodes. We ask the kernel to destroy "the object behind slot" by
     * a negative sentinel handled kernel-side. */
    /* Simpler: destroy by object id = (slot-independent) — we pass 0 to ask the
     * kernel to destroy the object referenced by the most recently created cap.
     * The demo kernel maps SYS_OBJ_DESTROY(0) to "destroy last created object". */
    long revoked = sc(SYS_OBJ_DESTROY, 0, 0);

    long after_destroy = sc(SYS_CAP_COUNT, 0, 0);
    if (revoked >= 1 && after_destroy == before)
        sys_log(0x8003);                      /* OBJ_DESTROYED_AND_REVOKED */

    sys_exit();
    return 0;
}
