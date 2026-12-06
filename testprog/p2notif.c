/* Phase2: notification + IRQ-as-capability.
 * 1. create a Notification (SYS_OBJ_CREATE type 5) -> cap slot
 * 2. bind timer IRQ (line 0) to it (SYS_IRQ_BIND)
 * 3. SYS_WAIT_NOTIFY: block until the timer tick signals it
 * -> proves an IRQ is delivered to a ring-3 waiter as a capability event.
 *
 * Cap slots: 0=clock, 1=notification.
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_OBJ_CREATE 20
#define SYS_IRQ_BIND 72
#define SYS_WAIT_NOTIFY 71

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
    sys_log(0xA001);                          /* P2_UP */
    long nslot = sc2(SYS_OBJ_CREATE, 5, 0x08 /*WRITE*/);
    if (nslot < 0) { sys_log(0xABAD); sys_exit(1); }
    sys_log(0xA002);                          /* P2_NOTIF_CREATED */

    if (sc2(SYS_IRQ_BIND, nslot, 0) != 0) { sys_log(0xAB01); sys_exit(2); }
    sys_log(0xA003);                          /* P2_IRQ_BOUND */

    sc1(SYS_WAIT_NOTIFY, nslot);              /* block until timer tick fires */
    sys_log(0xA004);                          /* P2_GOT_TICK */
    sys_exit(0);
    return 0;
}
