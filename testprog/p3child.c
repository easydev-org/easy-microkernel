/* P3 child: exits with code 7. */
#define SYS_EXIT 2
static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
long _start(void) {
    sc1(SYS_EXIT, 7);
    for (;;) {}
}
