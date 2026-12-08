/* Multi-word IPC + waiting-queue test.
 *
 * Built three times with -DDATA=<distinct value> as ipcsendA/B/C.elf: each is a
 * concurrent sender that sends a 3-word message to endpoint 1, all distinct.
 * ipcqueue.elf is the receiver: it collects exactly 3 messages and reports how
 * many words it got, verifying every distinct sender was preserved.
 *
 * With the OLD single-slot rendezvous only one sender could be parked at a time
 * (a second overwrote the first), so the receiver would see fewer than 3. With
 * the queue-based rendezvous all 3 are preserved.
 */
#define SYS_LOG  1
#define SYS_EXIT 2
#define SYS_SENDV 55
#define SYS_RECVV 56

static long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}

#ifdef SENDER
long _start(void) {
    unsigned long msg[3] = { DATA, DATA + 1, DATA + 2 };
    sc3(SYS_SENDV, 1, (long)msg, 3);   /* blocks until the receiver takes it */
    sc3(SYS_EXIT, 0, 0, 0);
    for (;;) {}
}
#else
long _start(void) {
    unsigned long got[3];
    unsigned long sum = 0;
    int nmsg = 0;
    /* Collect 3 messages; each carries 3 words. Poll-with-yield until we have
     * 3 rendezvous (senders may arrive in any order). */
    for (int tries = 0; tries < 100000 && nmsg < 3; tries++) {
        long n = sc3(SYS_RECVV, 1, (long)got, 3);
        if (n == 3) { sum += got[0]; nmsg++; }
        else sc3(52 /*SYS_YIELD*/, 0, 0, 0);
    }
    /* DATA set is {0xA0,0xB0,0xC0} -> first words sum = 0x1E0 when all 3 seen. */
    if (nmsg == 3 && sum == 0xA0u + 0xB0u + 0xC0u)
        sc3(SYS_LOG, 0x3001 /*IPCQ_OK*/, 0, 0);
    else
        sc3(SYS_LOG, 0x3002 /*IPCQ_BAD*/, 0, 0);
    sc3(SYS_EXIT, 0, 0, 0);
    for (;;) {}
}
#endif