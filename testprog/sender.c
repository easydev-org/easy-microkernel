/* M4 sender task (ring 3): sends word 0xCAFE plus its slot-1 capability
 * (an ep3 SEND cap) to endpoint 1, then exits. The kernel verifies the
 * receiver's table gained that transferred capability. */

static long sys_send(long ep, long word, long capslot) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(10L), "D"(ep), "S"(word), "d"(capslot)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long tag) {
    __asm__ volatile("int $0x80" :: "a"(1L), "D"(tag) : "memory", "rcx", "r11");
}
static void sys_exit(void) {
    __asm__ volatile("int $0x80" :: "a"(2L) : "memory", "rcx", "r11");
    for (;;) {}
}

long _start(void) {
    sys_log(0x1001);              /* SEND_TAG1: sender is alive */
    /* slots: 0 = clock page, 1 = ep1 SEND, 2 = ep3 SEND (the cap we transfer) */
    sys_send(1, 0xCAFE, 2);
    sys_log(0x1002);              /* SEND_DONE */
    sys_exit();
    return 0;
}
