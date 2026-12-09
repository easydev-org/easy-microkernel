# seL4bench (x86_64/pc99) — prebuilt reference images

Built from source (seL4 17.0.0-28-g3d1333260 + sel4bench, `-DKernelPlatform=pc99
-DKernelSel4Arch=x86_64 -DKernelIsMCS=OFF`, Release). Committed so the CI
`sel4bench` job can run seL4 on the **same** GitHub nested-KVM runner as easyos,
giving an apples-to-apples easyos-vs-seL4 ratio in that environment (and thus
separating a genuine kernel-efficiency gap from the virtualisation tax of nested
KVM vs the bare-metal dev host).

Only the IPC microbenchmark is enabled (main.c patched to `ipc_benchmark_new()`
only; `irquser` aborts under qemu because it needs a PIT IOPort cap the
simulated platform does not expose).

Run (same command both on bare-metal kvmdev and the CI runner):
```
qemu-system-x86_64 -machine q35,accel=kvm -cpu host -m 2048 -smp 1 \
  -kernel bench/sel4/kernel-x86_64-pc99 \
  -initrd bench/sel4/sel4benchapp-image-x86_64-pc99 \
  -nographic -serial mon:stdio -no-reboot
```
Read the `JSON OUTPUT ... END JSON OUTPUT` block; `seL4_Call` + `seL4_ReplyRecv`
means are the per-op cycles.
