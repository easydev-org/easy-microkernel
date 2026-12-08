/* Decompose IPC round-trip cost: measure a cheap syscall (SYS_CAP_COUNT) N times
 * to isolate the `int 0x80` entry+dispatch cost, vs the full IPC round-trip.
 * Client exits with code = cheap-syscall cycles/op. Compare against ipcbench's
 * round-trip number to see whether the syscall entry or the context switch /
 * CR3 reload dominates. */
#define SYS_EXIT 2
#define SYS_CAP_COUNT 22

static inline long sc1(long n) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n) : "memory", "rcx", "r11");
    return r;
}
static inline unsigned long long rdtsc(void) {
    unsigned int lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((unsigned long long)hi << 32) | lo;
}

#define N 100000
long _start(void) {
    unsigned long long t0 = rdtsc();
    for (int i = 0; i < N; i++) sc1(SYS_CAP_COUNT);
    unsigned long long t1 = rdtsc();
    unsigned long long per = (t1 - t0) / N;
    sc1((long)0); /* keep shape */
    __asm__ volatile("int $0x80" :: "a"(SYS_EXIT), "D"(per) : "memory", "rcx", "r11");
    for (;;) {}
}