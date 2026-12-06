/* Real filesystem server (ring 3) backed by the virtio-blk disk.
 *
 * Implements an IPC protocol over caps; file data and the directory listing live
 * in the shared page (zero-copy), only small scalars cross IPC.
 *
 * Protocol on endpoint 50 (req) / 51 (reply), shared page at cap slot 2:
 *   req word >= 0   = cat file <word>:
 *                        reply = length (>0) or 0 on error
 *                        page[0..len]      = file contents
 *                        page[1024..1056]  = file name (NUL-padded)
 *   req word == -2  = ls (list directory):
 *                        reply = file count
 *                        page[i*40 ..]     = dir entry i: name[32] + length(u64)
 *   req word == -1  = stop the server
 *
 * Cap slots (0 = clock): 1 = Block, 2 = shared page, 3 = ep50 RECV, 4 = ep51 SEND. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24

#define PAGE_SLOT 1
#define DRV_REQ 60
#define DRV_REP 61
#define REQ_EP 50
#define REP_EP 51
#define MAX_FILES 8

#define NAME_OFF 1024
#define DIR_ENTRY 40   /* name[32] + length(u64) */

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
static void sys_log(long t) { sc1(SYS_LOG, t); }
static void sys_exit(void) { sc1(SYS_EXIT, 0); for (;;) {} }

/* Ask the ring-3 blk driver to read `sector` into page slot `slot` (0..7). */
static long drv_read(unsigned long sector, unsigned long slot) {
    sc3(SYS_SEND, DRV_REQ, (long)(sector * 8 + slot), -1);
    return sc1(SYS_RECV, DRV_REP);
}

static unsigned long rd64(const unsigned char *p) {
    unsigned long v = 0;
    for (int i = 7; i >= 0; i--) v = (v << 8) | p[i];
    return v;
}
static void wr64(unsigned char *p, unsigned long v) {
    for (int i = 0; i < 8; i++) { p[i] = (unsigned char)(v & 0xff); v >>= 8; }
}

struct entry { unsigned long data_sector, length; char name[32]; };

long _start(void) {
    sys_log(0x7001);                         /* FSDSK_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x7BAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* Read the superblock (sector 0) from disk (via the ring-3 driver). */
    long rc = drv_read(0, 0);
    if (rc != 0) { sys_log(0x7B00 + (rc & 0xf)); sys_exit(); }

    if (!(page[0]=='E'&&page[1]=='A'&&page[2]=='S'&&page[3]=='Y'&&
          page[4]=='F'&&page[5]=='S'&&page[6]=='0'&&page[7]=='1')) {
        sys_log(0x7BAD); sys_exit();
    }
    unsigned long count = rd64((const unsigned char*)(page + 8));
    if (count > MAX_FILES) count = MAX_FILES;
    struct entry ents[MAX_FILES];
    for (unsigned long i = 0; i < count; i++) {
        const unsigned char *e = (const unsigned char*)(page + 16 + i*64);
        ents[i].data_sector = rd64(e + 32);
        ents[i].length = rd64(e + 40);
        for (int k = 0; k < 32; k++) ents[i].name[k] = (char)e[k];
    }
    sys_log(0x7002);                         /* FSDSK_PARSED */
    sys_log(0x7100 + (long)count);           /* 0x7100 + file count */

    /* Build the directory listing into the shared page once (so ls is served
     * straight from the parsed on-disk table, not from client-side names). */
    for (unsigned long i = 0; i < count; i++) {
        unsigned char *d = (unsigned char*)(page + i * DIR_ENTRY);
        for (int k = 0; k < 32; k++) d[k] = (unsigned char)ents[i].name[k];
        wr64(d + 32, ents[i].length);
    }

    for (;;) {
        long req = sc1(SYS_RECV, REQ_EP);
        if (req == -1) break;                /* stop */
        if (req == -2) {                     /* ls: directory listing already in page */
            /* Rebuild in case a prior cat overwrote the page. */
            for (unsigned long i = 0; i < count; i++) {
                unsigned char *d = (unsigned char*)(page + i * DIR_ENTRY);
                for (int k = 0; k < 32; k++) d[k] = (unsigned char)ents[i].name[k];
                wr64(d + 32, ents[i].length);
            }
            sc3(SYS_SEND, REP_EP, (long)count, -1);
            continue;
        }
        if (req == -3) {                     /* mount: report fs type name + file count */
            const char *nm = "easyfs";
            int k = 0;
            for (; nm[k]; k++) page[k] = (unsigned char)nm[k];
            page[k] = 0;
            wr64((unsigned char*)(page + 16), count);
            sc3(SYS_SEND, REP_EP, 1, -1);
            continue;
        }
        if (req < 0 || (unsigned long)req >= count) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        /* cat file req: read its data sector into page slot 0, name at NAME_OFF. */
        long r = drv_read(ents[req].data_sector, 0);
        if (r != 0) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        for (int k = 0; k < 32; k++) page[NAME_OFF + k] = (unsigned char)ents[req].name[k];
        sc3(SYS_SEND, REP_EP, ents[req].length, -1);
    }
    sc3(SYS_SEND, DRV_REQ, -1, -1);          /* stop the blk driver */
    sys_log(0x7003);                         /* FSDSK_DONE */
    sys_exit();
    return 0;
}
