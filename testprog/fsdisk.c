/* Real filesystem server (ring 3) backed by the virtio-blk disk.
 *
 * Implements the SAME IPC protocol as the earlier in-memory fs server:
 *   req  : client -> send(50, file_id)
 *   reply: server -> send(51, length)      (data is in the shared page)
 * So the client is UNCHANGED — this demonstrates swapping a filesystem server
 * behind an identical capability interface.
 *
 * On startup it reads the superblock (sector 0) from the disk via SYS_BLK_READ
 * into the shared page, parses the easyfs file table, then serves `ls`/`cat`
 * content by reading each file's data sector from the disk.
 *
 * Cap slots (0 = clock): 1 = Block, 2 = shared page, 3 = ep50 RECV, 4 = ep51 SEND.
 * The shared page doubles as the disk-read buffer and the client data plane. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11
#define SYS_SHARED_MAP 24
#define SYS_BLK_READ 31

#define BLK_SLOT 1
#define PAGE_SLOT 2
#define REQ_EP 50
#define REP_EP 51
#define MAX_FILES 8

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

static unsigned long rd64(const unsigned char *p) {
    unsigned long v = 0;
    for (int i = 7; i >= 0; i--) v = (v << 8) | p[i];
    return v;
}

struct entry { unsigned long data_sector, length; };

long _start(void) {
    sys_log(0x7001);                         /* FSDSK_UP */
    long va = sc1(SYS_SHARED_MAP, PAGE_SLOT);
    if (va <= 0) { sys_log(0x7BAD); sys_exit(); }
    volatile unsigned char *page = (volatile unsigned char *)va;

    /* Read the superblock (sector 0) from disk into the shared page. */
    long rc = sc3(SYS_BLK_READ, BLK_SLOT, 0, PAGE_SLOT);
    if (rc != 0) { sys_log(0x7BAD); sys_exit(); }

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
    }
    sys_log(0x7002);                         /* FSDSK_PARSED */
    sys_log(0x7100 + (long)count);           /* 0x7100 + file count */

    /* Serve requests until client stops. We serve until we get a negative id. */
    for (;;) {
        long id = sc1(SYS_RECV, REQ_EP);
        if (id < 0) break;
        if ((unsigned long)id >= count) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        /* Read the file's data sector from disk into the shared page. */
        long r = sc3(SYS_BLK_READ, BLK_SLOT, ents[id].data_sector, PAGE_SLOT);
        if (r != 0) { sc3(SYS_SEND, REP_EP, 0, -1); continue; }
        sc3(SYS_SEND, REP_EP, ents[id].length, -1);
    }
    sys_log(0x7003);                         /* FSDSK_DONE */
    sys_exit();
    return 0;
}
