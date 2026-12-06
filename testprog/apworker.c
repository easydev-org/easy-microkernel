/* AP worker: exits immediately with a magic code. The kernel records the exit
 * (no serial, no loops) so we can cleanly detect ring-3 completion on an AP. */
#define SYS_EXIT 2
static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
long _start(void) {
    sc1(SYS_EXIT, 0xE0A1);
    for (;;) {}
}
