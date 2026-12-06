/* P3: user-space ELF loader.
 * Receives a child ELF (placed by the kernel in a shared page the caller maps)
 * as [u64 len][bytes]. Parses the ELF64 program headers in user space, builds a
 * segment list, calls SYS_TASK_CREATE (ELF-agnostic kernel mechanism), waits for
 * the child, and checks its exit code == 7.
 *
 * This proves the ELF *policy* can live in user space: the kernel only copies
 * memory segments and creates the task.
 *
 * Cap slots: 0=clock, 1=region holding [len][child ELF].
 */
#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_REGION_MAP 61
#define SYS_TASK_CREATE 80
#define SYS_WAIT 51

#define PAGE_SLOT 1

static inline long sc1(long n, long a) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a) : "memory", "rcx", "r11");
    return r;
}
static inline long sc2(long n, long a, long b) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b) : "memory", "rcx", "r11");
    return r;
}
static inline long sc4(long n, long a, long b, long c, long d) {
    long r;
    register long r10 __asm__("r10") = d;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(long c) { sc1(SYS_EXIT, c); for (;;) {} }

static unsigned long rd64(const unsigned char *p) {
    unsigned long v = 0;
    for (int i = 7; i >= 0; i--) v = (v << 8) | p[i];
    return v;
}
static unsigned rd32(const unsigned char *p) {
    return (unsigned)p[0] | ((unsigned)p[1] << 8) | ((unsigned)p[2] << 16) | ((unsigned)p[3] << 24);
}

#define PT_LOAD 1

long _start(void) {
    sys_log(0xC001);                          /* P3_UP */
    long va = sc1(SYS_REGION_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0xCBAD); sys_exit(1); }
    unsigned char *base = (unsigned char *)va;
    unsigned long len = *(volatile unsigned long *)base;
    unsigned char *elf = base + 8;
    if (len < 64 || elf[0] != 0x7f || elf[1] != 'E') { sys_log(0xCB01); sys_exit(2); }

    unsigned long entry = rd64(elf + 24);
    unsigned long phoff = rd64(elf + 32);
    unsigned phentsize = (unsigned)elf[54] | ((unsigned)elf[55] << 8);
    unsigned phnum = (unsigned)elf[56] | ((unsigned)elf[57] << 8);

    unsigned long segs[16 * 4];
    int n = 0;
    for (unsigned i = 0; i < phnum && n < 16; i++) {
        unsigned char *ph = elf + phoff + (unsigned long)i * phentsize;
        unsigned type = rd32(ph + 0);
        if (type != PT_LOAD) continue;
        unsigned long off = rd64(ph + 8);
        unsigned long vaddr = rd64(ph + 16);
        unsigned long filesz = rd64(ph + 32);
        unsigned long memsz = rd64(ph + 40);
        segs[n*4+0] = vaddr;
        segs[n*4+1] = filesz;
        segs[n*4+2] = memsz;
        segs[n*4+3] = (unsigned long)(elf + off);
        n++;
    }
    if (n == 0) { sys_log(0xCB02); sys_exit(3); }

    /* user stack top: high, page aligned */
    unsigned long stack = 0x81ff0000UL;
    long tid = sc4(SYS_TASK_CREATE, entry, stack, (long)segs, n);
    if (tid < 0) { sys_log(0xCB03); sys_exit(4); }
    sys_log(0xC002);                          /* P3_LOADED */

    long code = sc1(SYS_WAIT, tid);
    sys_log(0xC100 + (code & 0xff));          /* 0xC107 if code==7 */
    sys_exit(0);
    return 0;
}
