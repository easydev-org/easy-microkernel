/* FPU/SSE context-switch test. Loads known patterns into xmm registers, then
 * yields many times (forcing the scheduler to switch to other tasks and back).
 * If the kernel saves/restores SIMD state per task, the xmm values survive every
 * switch. Exits 0xE0A2 on success, 0xBAD on corruption. Uses SSE, so it only
 * runs because the kernel enables CR4.OSFXSR and fxsave/fxrstor per task. */
#define SYS_EXIT 2
#define SYS_YIELD 52

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}

long _start(void) {
    /* Distinct patterns in four xmm registers. */
    __asm__ volatile(
        "movdqu %0, %%xmm0\n\t"
        "movdqu %1, %%xmm1\n\t"
        "movdqu %2, %%xmm2\n\t"
        "movdqu %3, %%xmm3\n\t"
        :
        : "m"(*(const char (*)[16])"\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11"),
          "m"(*(const char (*)[16])"\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22\x22"),
          "m"(*(const char (*)[16])"\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33\x33"),
          "m"(*(const char (*)[16])"\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44\x44")
        : "xmm0", "xmm1", "xmm2", "xmm3");

    for (int i = 0; i < 200; i++) {
        sc1(SYS_YIELD, 0);              /* give the scheduler a chance to switch */
        /* Verify every xmm register still holds its pattern. */
        unsigned int b0 = 0, b1 = 0, b2 = 0, b3 = 0;
        __asm__ volatile("movd %%xmm0, %0" : "=r"(b0));
        __asm__ volatile("movd %%xmm1, %0" : "=r"(b1));
        __asm__ volatile("movd %%xmm2, %0" : "=r"(b2));
        __asm__ volatile("movd %%xmm3, %0" : "=r"(b3));
        if ((b0 & 0xff) != 0x11 || (b1 & 0xff) != 0x22 ||
            (b2 & 0xff) != 0x33 || (b3 & 0xff) != 0x44) {
            sc1(SYS_EXIT, 0xBAD);
        }
    }
    sc1(SYS_EXIT, 0xE0A2);
    for (;;) {}
}