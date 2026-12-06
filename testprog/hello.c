/* A tiny freestanding static ELF used as the target for the M2 ELF loader test.
 * No libc. `_start` is the ELF entry point: it reads .data, computes a small
 * value, and returns it in RAX. The kernel calls the ELF entry as
 * `extern "C" fn() -> i64` and checks the result, proving that load_in_place()
 * mapped both .text and .data to their link-time addresses.
 *
 * Built with: gcc -ffreestanding -nostdlib -static -no-pie -O2
 */

long greeting_value = 0x4d4b454c46; /* "MKELF" magic-ish, lives in .data */

static long compute(long x) {
    long acc = 0;
    for (long i = 0; i < x; i++) acc += i;
    return acc + greeting_value;
}

/* Expected: compute(10) = 45, so result = 0x4d4b454c46 + 45. */
long _start(void) {
    return compute(10);
}
