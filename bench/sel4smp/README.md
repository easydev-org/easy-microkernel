# seL4 SMP (multi-core) benchmark — same-host comparison vs easyos

The checked-in `bench/sel4/` images are a **single-core** seL4 build (`-smp 1`,
per its README), so they cannot measure concurrent multi-core IPC. To compare
multi-core against seL4's big-lock SMP kernel we build seL4 **with SMP** from
source and patch its `smp` benchmark to time with TSC instead of the PIT/ltimer
(which cannot initialise under qemu here).

## Build (reproducible)

```
mkdir /tmp/sel4smp && cd /tmp/sel4smp
repo init -u https://github.com/seL4/sel4bench-manifest.git -b master
repo sync -j8
# easy-settings.cmake: add  set(KernelMaxNumNodes "1" CACHE STRING ...)
mkdir build_smp && cd build_smp
../griddle --PLATFORM=x86_64 --SMP=ON --IPC=OFF --IRQUSER=OFF --SCHED=OFF \
    --SIGNAL=OFF --MAPPING=OFF --SYNC=OFF --FAULT=OFF --HARDWARE=OFF \
    --VCPU=OFF --RELEASE=ON --KernelMaxNumNodes=4
ninja
# -> images/kernel-x86_64-pc99  images/sel4benchapp-image-x86_64-pc99
```

Requires: `xmllint` (libxml2-utils), python `lxml`, `protobuf`, `jinja2`,
`pyelftools`, `ply`, and `ninja` (pip install works).

## TSC patches (why)

`benchmark_init_timer()` calls `ltimer_default_init()` -> the pc99 PIT needs an
IOPort cap the simulated platform does not expose
(`arch_simple_get_IOPort_cap not implemented`), so the smp bench aborts before
measuring. The patches:

- `smp_main.c.tsc.patched`
  - `wait_for_benchmark()` = busy-wait a fixed TSC budget (`SMP_WINDOW_CYCLES`)
    via `sel4bench_get_cycle_count()` (rdtsc), instead of waiting on a timer IRQ.
  - `benchmark_multicore_do_ping_pong()` reports **per-pair cycles/op** =
    `window_cycles * N / total_pings` (same quantity easyos's mcbench prints).
  - Topology aligned to easyos: the **BSP (core 0) is the monitor** (its TSC
    busy-wait would otherwise starve a pair sharing its core), each pair is
    pinned to a distinct AP core `1..N-1`. `nr_cores = total_cores - 1`.
  - delay = 0 (no injected idle delay; easyos has none either).
- `support.c.patched`: `benchmark_init_timer()` keeps the utspace/rpc setup but
  **skips the ltimer init** (no hardware timer needed).
- `smp.h.patched`: a single `no-delay` test parameter.

## Run

```
qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 4 -m 2G \
  -nographic -kernel kernel-smp4-x86_64-pc99 \
  -initrd sel4benchapp-image-x86_64-pc99
```
Read the `JSON OUTPUT ... END JSON` block; `Mean` of the `SMP Benchmark` result
for `Cores=N` is the per-pair Call+ReplyRecv round-trip cycles/op with N
concurrent pinned pairs.

## Measured (same kvmdev host, `-smp 4`, topology-aligned, per-pair cycles/op)

| concurrent pairs | easyos (per-core locks) | seL4 SMP (big lock) |
|---|---|---|
| 1 pair  | ~1450 | ~2400 |
| 3 pairs | ~2440 (median of 8) | ~5155 (median of 3) |

At 3 concurrent pairs easyos is ~2.1x faster per pair than seL4-SMP, and at a
single pair ~1.65x faster. The gap widens with concurrency, which is the expected
effect of seL4's single big kernel lock:
seL4's per-pair cost climbs from ~2400 (1 pair) to ~5155 (3 pairs) while easyos
stays ~1450 -> ~2440.

See `docs/KERNEL-ABI.md` "Multi-core" section for the full write-up.

## Measurement notes (important for reproducibility)

The host is 2× Xeon 8336C (2 NUMA nodes, SMT on, 128 logical CPUs) shared by
other pods. **Pin the qemu process to distinct physical cores** or the scheduler
may place two of the guest's vCPUs on the two SMT threads of ONE physical core
(or straddle NUMA), which halves throughput nondeterministically (observed: an
unpinned 3-pair run jumping from ~2500 to ~5000 cycles/op, ~2x, purely from
placement — NOT the kernel). Use e.g.:

```
taskset -c 0,2,4,6 qemu-system-x86_64 ...
```

(the even cores 0,2,4,6 are distinct physical cores on node 0; their SMT
siblings are 64,66,68,70, which we avoid). With pinning, both easyos and seL4 are
stable run-to-run.

## Final pinned comparison (same host, `-smp 4`, per-pair cycles/op)

| concurrent pairs | easyos (per-core locks) | seL4 SMP (big lock) | easyos faster |
|---|---|---|---|
| 1 pair  | ~1450 | ~2457 | ~1.7x |
| 3 pairs | **~2500** (median of 5) | **~5186** (median of 4) | **~2.1x** |

seL4's per-pair cost grows ~2457 -> ~5186 from 1 -> 3 pairs (single big-lock
serialization); easyos stays ~1450 -> ~2500.
