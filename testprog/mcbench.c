#define SYS_EXIT 2
#define SYS_CALL 58
#define SYS_RECV 11
#define SYS_REPLY 89
#define SYS_REPLY_RECV 66
#define SYS_DISABLE_FPU 67
#define N 5000
static inline long sc3(long n,long a,long b,long c){long r;__asm__ volatile("syscall":"=a"(r):"a"(n),"D"(a),"S"(b),"d"(c):"rcx","r11","memory");return r;}
static inline long sc1(long n,long a){long r;__asm__ volatile("syscall":"=a"(r):"a"(n),"D"(a):"rcx","r11","memory");return r;}
static inline unsigned long long rdtsc(void){unsigned lo,hi;__asm__ volatile("rdtsc":"=a"(lo),"=d"(hi));return ((unsigned long long)hi<<32)|lo;}
long _start(void){
    long arg; __asm__ volatile("":"=D"(arg));
    long role=(arg>>40)&1; unsigned long req=((unsigned long)arg>>20)&0xFFFFF; unsigned long rep=(unsigned long)arg&0xFFFFF;
    sc1(SYS_DISABLE_FPU,0);
    if(role==1){ long w=sc1(SYS_RECV,req); for(long i=1;i<N;i++) w=sc3(SYS_REPLY_RECV,req,0,w+1); sc1(SYS_REPLY,w+1); sc1(SYS_EXIT,0); }
    else { unsigned long long t0=rdtsc(); for(long i=0;i<N;i++) sc3(SYS_CALL,req,rep,(long)i); unsigned long long t1=rdtsc(); sc1(SYS_EXIT,(long)((t1-t0)/N)); }
    for(;;){}
}
