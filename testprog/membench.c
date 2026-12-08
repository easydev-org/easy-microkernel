/* Memory-subsystem microbenchmark: measures userspace memory bandwidth (and a
 * little compute) so we have more than just syscall/IPC numbers.
 *   - memset bandwidth  (write)
 *   - memcpy bandwidth  (read+write)
 * Exit code packs two scaled values: high32 = memset MB/s, low32 = memcpy MB/s
 * (computed from cycles, assuming the measured TSC frequency is passed via the
 * clock page; here we derive using a fixed ~2.5GHz assumption is wrong, so we
 * instead report bytes/cycle*1000 to stay frequency-independent).
 */
#define SYS_EXIT 2
#include <stdint.h>

static inline uint64_t rdtsc(void) {
    uint32_t lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((uint64_t)hi << 32) | lo;
}

#define SZ (1u << 20)      /* 1 MiB working set */
#define REPS 200
static unsigned char buf[SZ], dst[SZ];

long _start(void) {
    /* memset: write SZ bytes, REPS times */
    uint64_t t0 = rdtsc();
    for (int r = 0; r < REPS; r++)
        for (unsigned i = 0; i < SZ; i += 8) *(uint64_t *)(buf + i) = 0x1122334455667788ull;
    uint64_t t1 = rdtsc();
    uint64_t cyc_memset = t1 - t0;

    /* memcpy: copy SZ bytes, REPS times */
    t0 = rdtsc();
    for (int r = 0; r < REPS; r++)
        for (unsigned i = 0; i < SZ; i += 8) *(uint64_t *)(dst + i) = *(uint64_t *)(buf + i);
    t1 = rdtsc();
    uint64_t cyc_memcpy = t1 - t0;

    /* bytes/cycle * 1000 (frequency-independent). low16 each, shifted. */
    uint64_t bytes = (uint64_t)SZ * REPS;
    uint64_t w_bpc1000 = bytes * 1000 / (cyc_memset ? cyc_memset : 1);  /* write */
    uint64_t c_bpc1000 = bytes * 1000 / (cyc_memcpy ? cyc_memcpy : 1);  /* copy  */
    /* pack: high32 = copy bpc*1000, low32 = write bpc*1000 */
    uint64_t packed = ((c_bpc1000 & 0xFFFFFFFF) << 32) | (w_bpc1000 & 0xFFFFFFFF);
    __asm__ volatile("int $0x80" :: "a"((long)SYS_EXIT), "D"(packed) : "memory", "rcx", "r11");
    for (;;) {}
}