/* Linux-side microbenchmark, comparable to easyos's numbers.
 * Measures, with rdtsc:
 *   - syscall entry+cost: getpid() (cheapest real syscall)
 *   - context-switch / round-trip via pipe ping-pong between two processes
 * Prints raw cycles to stdout, then powers off. Static, no libc beyond syscalls.
 */
#include <unistd.h>
#include <sys/wait.h>
#include <sys/syscall.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <fcntl.h>

static inline uint64_t rdtsc(void) {
    uint32_t lo, hi;
    __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
    return ((uint64_t)hi << 32) | lo;
}

#define N 200000
static long sys_getpid(void) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"((long)SYS_getpid) : "rcx","r11","memory");
    return r;
}

int main(void) {
    /* 1) cheap syscall: getpid N times */
    uint64_t t0 = rdtsc();
    for (int i = 0; i < N; i++) sys_getpid();
    uint64_t t1 = rdtsc();
    uint64_t per_syscall = (t1 - t0) / N;
    uint64_t per_open = 0;

    /* 2) pipe round-trip between parent+child: parent writes 1 byte, child reads
     * then writes back; measure parent-observed round-trip cycles. */
    int p2c[2], c2p[2];
    if (pipe(p2c) || pipe(c2p)) { printf("pipe fail\n"); return 1; }
    pid_t pid = fork();
    if (pid == 0) {
        char b;
        for (int i = 0; i < N; i++) {
            if (read(p2c[0], &b, 1) != 1) _exit(1);
            if (write(c2p[1], &b, 1) != 1) _exit(1);
        }
        _exit(0);
    }
    char b = 'x';
    t0 = rdtsc();
    for (int i = 0; i < N; i++) {
        if (write(p2c[1], &b, 1) != 1) break;
        if (read(c2p[0], &b, 1) != 1) break;
    }
    t1 = rdtsc();
    uint64_t per_pipe = (t1 - t0) / N;
    int st; waitpid(pid, &st, 0);

    /* 3) POSIX open->read->close workload on a tmpfs file (comparable to the
     * easyos user-space POSIX server workload). */
    {
        int fd0 = open("/tmp/benchfile", O_CREAT|O_RDWR, 0600);
        if (fd0 >= 0) { const char *m = "hello posix\n"; if (write(fd0, m, 12)) {} close(fd0); }
        t0 = rdtsc();
        for (int i = 0; i < N; i++) {
            int fd = open("/tmp/benchfile", O_RDONLY);
            if (fd >= 0) { if (read(fd, &b, 1)) {} close(fd); }
        }
        t1 = rdtsc();
        per_open = (t1 - t0) / N;
    }

    printf("EASYOS_LINUX_BENCH syscall_getpid=%llu pipe_roundtrip=%llu open_read_close=%llu\n",
           (unsigned long long)per_syscall, (unsigned long long)per_pipe,
           (unsigned long long)per_open);
    fflush(stdout);
    return 0;
}