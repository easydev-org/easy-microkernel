// Host-side /dev/kvm A/B with real headers: 64-bit long-mode guest -> HLT.
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <linux/kvm.h>

#define MEMSZ 0x400000
#define CODE_GPA 0x8000

int main(void) {
    int kvm = open("/dev/kvm", O_RDWR);
    if (kvm < 0) { perror("open /dev/kvm"); return 1; }
    int vm = ioctl(kvm, KVM_CREATE_VM, 0);
    if (vm < 0) { perror("KVM_CREATE_VM"); return 1; }
    unsigned char *m = mmap(0, MEMSZ, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0);
    if (m == MAP_FAILED) { perror("mmap"); return 1; }
    memset(m, 0, MEMSZ);
    struct kvm_userspace_memory_region rg = { .slot=0, .guest_phys_addr=0, .memory_size=MEMSZ, .userspace_addr=(unsigned long)m };
    if (ioctl(vm, KVM_SET_USER_MEMORY_REGION, &rg) < 0) { perror("mem region"); return 1; }
    unsigned long *pml4=(unsigned long*)(m+0x1000),*pdpt=(unsigned long*)(m+0x2000),*pd=(unsigned long*)(m+0x3000);
    pml4[0]=0x2000|3; pdpt[0]=0x3000|3; pd[0]=3|0x80; pd[1]=0x200000|3|0x80;
    m[CODE_GPA]=0xF4;
    int vcpu = ioctl(vm, KVM_CREATE_VCPU, 0);
    if (vcpu < 0) { perror("KVM_CREATE_VCPU"); return 1; }
    int runsz = ioctl(kvm, KVM_GET_VCPU_MMAP_SIZE, 0);
    struct kvm_run *run = mmap(0, runsz, PROT_READ|PROT_WRITE, MAP_SHARED, vcpu, 0);
    if (run == MAP_FAILED) { perror("mmap run"); return 1; }
    struct kvm_sregs s; memset(&s,0,sizeof s);
    if (ioctl(vcpu, KVM_GET_SREGS, &s) < 0) { perror("GET_SREGS"); return 1; }
    s.cr0 = 0x80000001UL; s.cr3 = 0x1000; s.cr4 = 0x20; s.efer = (1<<8)|(1<<10);
    s.cs.base=0;s.cs.limit=0xffffffff;s.cs.selector=0x8;s.cs.type=0xb;s.cs.present=1;s.cs.s=1;s.cs.l=1;s.cs.g=1;
    s.ds.base=0;s.ds.limit=0xffffffff;s.ds.selector=0x10;s.ds.type=3;s.ds.present=1;s.ds.db=1;s.ds.s=1;s.ds.g=1;
    s.es=s.ds;s.fs=s.ds;s.gs=s.ds;s.ss=s.ds;
    s.tr.type=0xb;s.tr.present=1;s.tr.selector=0x18;s.tr.limit=0x67; s.ldt.unusable=1;
    if (ioctl(vcpu, KVM_SET_SREGS, &s) < 0) { perror("SET_SREGS"); return 1; }
    struct kvm_regs r; memset(&r,0,sizeof r); r.rip=CODE_GPA; r.rflags=2; r.rsp=0x9000;
    if (ioctl(vcpu, KVM_SET_REGS, &r) < 0) { perror("SET_REGS"); return 1; }
    printf("running...\n");
    for (int i=0;i<20;i++) {
        if (ioctl(vcpu, KVM_RUN, 0) < 0) { perror("KVM_RUN"); return 1; }
        if (run->exit_reason == KVM_EXIT_HLT) { printf("SUCCESS: 64-bit long-mode guest entered + HLT\n"); return 0; }
        if (run->exit_reason == KVM_EXIT_FAIL_ENTRY) { printf("FAIL_ENTRY hw=%#llx\n", (unsigned long long)run->fail_entry.hardware_entry_failure_reason); return 2; }
        if (run->exit_reason == KVM_EXIT_SHUTDOWN) { printf("SHUTDOWN\n"); return 2; }
        printf("exit=%u\n", run->exit_reason);
    }
    return 3;
}
