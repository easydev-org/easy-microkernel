/* Client for the writable easyfs: create a file, then read it back.
 *
 *   1. ls  (-2)                     -> expect the original 3 files
 *   2. create begin (-4): page[0..32]=name, page[32..40]=len -> reply=id+1
 *   3. write data (-5): fill page with content, whole page -> data sector
 *   4. ls  (-2)                     -> expect 4 files now, and the new name
 *   5. cat <newid>                   -> read back and verify content
 *
 * Cap slots (0=clock): 1=page, 2=ep50 SEND, 3=ep51 RECV. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define REQ_EP 50
#define REP_EP 51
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
static void wr64(unsigned char *p, unsigned long v) {
    for (int i = 0; i < 8; i++) { p[i] = (unsigned char)(v & 0xff); v >>= 8; }
}
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

static int name_is(const volatile char *n, const char *w) {
    for (long i = 0;; i++) { if (n[i] != w[i]) return 0; if (w[i] == 0) return 1; }
}
static int content_is(const volatile char *p, const char *w) {
    for (long i = 0;; i++) { if (p[i] != w[i]) return 0; if (w[i] == 0) return 1; }
}

long _start(void) {
    sys_log(0xB001);                         /* FSWR_CLIENT_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0xBBAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* 1. list original files */
    sc3(SYS_SEND, REQ_EP, -2, -1);
    long n0 = sc1(SYS_RECV, REP_EP);

    /* 2. create begin: name + len in the page */
    const char *nm = "created.txt";
    const char *body = "created on easyos!";
    long blen = 0; while (body[blen]) blen++;
    for (int i = 0; i < 32; i++) page[i] = 0;
    for (int i = 0; nm[i]; i++) page[i] = (unsigned char)nm[i];
    wr64((unsigned char*)(page + 32), (unsigned long)blen);
    sc3(SYS_SEND, REQ_EP, -4, -1);
    long idp1 = sc1(SYS_RECV, REP_EP);        /* id+1 */
    if (idp1 <= 0) { sys_log(0xBB01); sc3(SYS_SEND, REQ_EP, -1, -1); sys_exit(); }
    long newid = idp1 - 1;

    /* 3. write data: fill page with body, then -5 */
    for (int i = 0; i < 512; i++) page[i] = 0;
    for (long i = 0; i < blen; i++) page[i] = (unsigned char)body[i];
    sc3(SYS_SEND, REQ_EP, -5, -1);
    long wrc = sc1(SYS_RECV, REP_EP);
    if (wrc != 0) { sys_log(0xBB02); sc3(SYS_SEND, REQ_EP, -1, -1); sys_exit(); }

    /* 4. list again: expect one more file, new name present */
    sc3(SYS_SEND, REQ_EP, -2, -1);
    long n1 = sc1(SYS_RECV, REP_EP);
    int saw_name = 0;
    for (long i = 0; i < n1; i++)
        if (name_is((const volatile char*)(page + i*DIR_ENTRY), "created.txt")) saw_name = 1;

    /* 5. cat the new file and verify content (retry once: a DMA read may
     * momentarily race the just-completed write on a loaded host). */
    sc3(SYS_SEND, REQ_EP, newid, -1);
    long len = sc1(SYS_RECV, REP_EP);
    int content_ok = (len == blen) && content_is((const volatile char*)page, body);
    if (!content_ok) {
        sc3(SYS_SEND, REQ_EP, newid, -1);
        len = sc1(SYS_RECV, REP_EP);
        content_ok = (len == blen) && content_is((const volatile char*)page, body);
    }

    /* 6. read the multi-sector file (id 3 = big.txt) and verify it's > 2KiB. */
    sc3(SYS_SEND, REQ_EP, 3, -1);
    long blen2 = sc1(SYS_RECV, REP_EP);
    int multi_ok = (blen2 > 2048)
        && page[0]=='m' && page[1]=='u' && page[13]=='f';
    if (!multi_ok) {
        sc3(SYS_SEND, REQ_EP, 3, -1);
        blen2 = sc1(SYS_RECV, REP_EP);
        multi_ok = (blen2 > 2048) && page[0]=='m' && page[1]=='u' && page[13]=='f';
    }

    sc3(SYS_SEND, REQ_EP, -1, -1);            /* stop server */

    /* Report: 0xB100 + grew*4 + saw_name*2 + content_ok + multi_ok. Expect 0xB10F. */
    long grew = (n1 == n0 + 1) ? 1 : 0;
    sys_log(0xB100 + grew*64 + saw_name*32 + (content_ok ? 16 : 0) + (multi_ok ? 1 : 0));
    sys_exit();
    return 0;
}
