/* M7 random client (ring 3).
 *
 * Holds SEND on endpoint 10 and RECV on endpoint 11. Sends N_REQ requests,
 * receives the server's replies, and checks they are non-zero and differ from
 * each other (i.e. real random-ish output came back through IPC). Logs how many
 * distinct replies it got. */

#define SYS_LOG 1
#define SYS_EXIT 2
#define SYS_SEND 10
#define SYS_RECV 11

#define REQ_EP 10
#define REP_EP 11
#define N_REQ 4

static inline long sys_recv(long ep) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_RECV), "D"(ep)
                     : "memory", "rcx", "r11");
    return r;
}
static inline long sys_send(long ep, long word) {
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"((long)SYS_SEND), "D"(ep), "S"(word),
                     "d"(-1L)
                     : "memory", "rcx", "r11");
    return r;
}
static void sys_log(long tag) {
    __asm__ volatile("int $0x80" :: "a"((long)SYS_LOG), "D"(tag) : "memory", "rcx", "r11");
}
static void sys_exit(void) {
    __asm__ volatile("int $0x80" :: "a"((long)SYS_EXIT) : "memory", "rcx", "r11");
    for (;;) {}
}

long _start(void) {
    sys_log(0x6001);                 /* RAND_CLIENT_UP */
    long replies[N_REQ];
    for (int i = 0; i < N_REQ; i++) {
        sys_send(REQ_EP, 0x1000 + i);       /* request */
        replies[i] = sys_recv(REP_EP);      /* blocking reply from server */
    }
    /* Count non-zero, pairwise-distinct replies. */
    int distinct = 0;
    for (int i = 0; i < N_REQ; i++) {
        if (replies[i] == 0) continue;
        int uniq = 1;
        for (int j = 0; j < i; j++)
            if (replies[i] == replies[j]) uniq = 0;
        if (uniq) distinct++;
    }
    sys_log(0x6000 + distinct);      /* 0x6000 + distinct count (expect 4) */
    sys_exit();
    return 0;
}
