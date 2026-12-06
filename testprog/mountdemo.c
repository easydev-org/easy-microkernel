/* Multi-fs mount demo (ring 3).
 *
 * This one client holds capabilities to TWO different filesystem servers at once
 * and talks to each by its own cap set — proving multiple fs backends coexist and
 * are selected purely by which capabilities you were granted.
 *
 *   fs A (disk easyfs): ep50 SEND / ep51 RECV, data page = slot 1
 *   fs B (memfs)      : ep52 SEND / ep53 RECV, data page = slot 2
 *
 * For each: mount (-3) to read the fs type name, then ls (-2) to list, then cat
 * file 0. Prints both listings and reports which fs types it mounted.
 *
 * Cap slots (0=clock): 1=pageA, 2=pageB, 3=ep50 SEND, 4=ep51 RECV, 5=ep52 SEND,
 *                      6=ep53 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_PUTS 27

#define PAGE_A 1
#define PAGE_B 2
#define DIR_ENTRY 40

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c)
                     : "memory", "rcx", "r11");
    return r;
}
static void puts_(const char *s) { sc1(SYS_PUTS, (long)s); }
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

static int name_is(const volatile char *n, const char *want) {
    for (long i = 0;; i++) {
        if (n[i] != want[i]) return 0;
        if (want[i] == 0) return 1;
    }
}
static void print_name(const volatile char *n) {
    char buf[33];
    int i = 0;
    for (; i < 32 && n[i]; i++) buf[i] = n[i];
    buf[i] = 0;
    puts_(buf);
}

/* Query mount type; returns length of name and leaves name in page. */
static long mount_type(long req_ep, long rep_ep) {
    sc3(SYS_SEND, req_ep, -3, -1);
    return sc1(SYS_RECV, rep_ep);
}
static long list(long req_ep, long rep_ep) {
    sc3(SYS_SEND, req_ep, -2, -1);
    return sc1(SYS_RECV, rep_ep);
}

long _start(void) {
    sys_log(0x7601);                         /* MOUNT_CLIENT_UP */
    long vaA = sc1(SYS_SHARED_MAP, PAGE_A);
    long vaB = sc1(SYS_SHARED_MAP, PAGE_B);
    if (vaA <= 0 || vaB <= 0) { sys_log(0x76BAD); sys_exit(); }
    volatile unsigned char *pa = (volatile unsigned char *)vaA;
    volatile unsigned char *pb = (volatile unsigned char *)vaB;

    long mounted = 0;

    /* --- fs A: disk easyfs, ep50/51 --- */
    mount_type(50, 51);
    puts_("mount /disk -> ");
    print_name((const volatile char *)pa);
    puts_("\n  ls /disk\n");
    if (name_is((const volatile char*)pa, "easyfs")) mounted++;
    long cnt = list(50, 51);
    long a_first_ok = (cnt >= 1) && name_is((const volatile char*)pa, "welcome.txt");
    for (long i = 0; i < cnt; i++) {
        puts_("    ");
        print_name((const volatile char*)(pa + i*DIR_ENTRY));
        puts_("\n");
    }

    /* --- fs B: memfs, ep52/53 --- */
    mount_type(52, 53);
    puts_("mount /mem -> ");
    print_name((const volatile char *)pb);
    puts_("\n  ls /mem\n");
    if (name_is((const volatile char*)pb, "memfs")) mounted++;
    long cnt2 = list(52, 53);
    long b_first_ok = (cnt2 >= 1) && name_is((const volatile char*)pb, "motd");
    for (long i = 0; i < cnt2; i++) {
        puts_("    ");
        print_name((const volatile char*)(pb + i*DIR_ENTRY));
        puts_("\n");
    }

    /* Stop both servers. */
    sc3(SYS_SEND, 50, -1, -1);
    sc3(SYS_SEND, 52, -1, -1);

    /* Report: 0x7700 + mounted*10 + a_first_ok + b_first_ok. Expect 0x7716. */
    sys_log(0x7700 + mounted * 10 + (a_first_ok ? 1 : 0) + (b_first_ok ? 1 : 0));
    sys_exit();
    return 0;
}
