/* M4 receiver task (ring 3): blocks on recv(ep1), expects word 0xCAFE, exits. */

static long sys_recv(long ep) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(11L), "D"(ep)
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
    sys_log(0x2001);            /* RECV_TAG1: receiver is alive */
    long v = sys_recv(1);       /* blocks until sender arrives */
    if (v == 0xCAFE)
        sys_log(0x2002);        /* RECV_OK */
    else
        sys_log(0x2003);        /* RECV_BAD */
    sys_exit();
    return 0;
}
