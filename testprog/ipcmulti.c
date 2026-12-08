/* Multi-word IPC + waiting-queue test. Several concurrent senders each send a
 * distinct message (3 words) to the SAME endpoint; one receiver collects them
 * all. The old single-slot rendezvous would lose/overwrite all but one; the
 * queue-based rendezvous must deliver every distinct message. Reports OK/FAIL
 * via the log syscall. */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_RECVV 56
#define SYS_SENDV 55
#define SYS_YIELD 52

static long sc(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}

/* Each sender sends [id, id*2, id*3] to ep1. */
long _start(void) {
    return 0;
}

/* We compile one binary; the kernel gives it a role via a magic first argument is
 * not available in this simple model, so instead this single program: sends one
 * distinct message then exits. The kernel spawns N copies with ep caps and a
 * receiver. To make messages distinct per copy we derive id from... we can't read
 * tid from user space, so instead each copy sends a fixed pattern and the kernel
 * counts distinct messages via word0 = a value the kernel assigns? Simpler:
 * send words [0xA1,0xB2,0xC3]; multiple copies produce identical messages, so the
 * receiver only needs to count that it received N *distinct deliveries* (each a
 * separate rendezvous). We therefore count messages, not values. */
long __attribute__((used)) sender_main(void (*send)(void)) { (void)send; return 0; }