# Kernel ABI (frozen)

This document **freezes** the easyos microkernel's userspace ABI. The kernel
provides *mechanisms only*; all policy (drivers, filesystems, networking,
shell, configuration) lives in ring-3 servers. From here, new functionality is
added by writing new user-space servers — the syscall numbers, argument order,
and object kinds below must not change incompatibly.

Freeze rules:
- Additions are allowed (new syscall numbers, new object kinds).
- Existing numbers, argument/return conventions, and object semantics are
  stable; a breaking change requires a documented `ABI version` bump.

## Calling convention

`int $0x80` (trap gate, DPL=3, IF preserved). Arguments: `rax` = syscall number,
`rdi, rsi, rdx, r10` = args 1..4. Return: `rax` (with `u64::MAX` = error).

## Syscalls

| # | Name | Args | Returns |
|---|---|---|---|
| 1 | `SYS_LOG` | rdi=tag | 0 |
| 2 | `SYS_EXIT` | rdi=exit code | (does not return) |
| 10 | `SYS_SEND` | rdi=ep, rsi=word, rdx=cap slot or -1 | 0 |
| 11 | `SYS_RECV` | rdi=ep | word |
| 20 | `SYS_OBJ_CREATE` | rdi=type(0 ep,1 page,2 block,3 net,5 notif), rsi=rights | cap slot |
| 21 | `SYS_OBJ_DESTROY` | rdi=object id (0 = last created) | revoked count |
| 22 | `SYS_CAP_COUNT` | — | count of held caps |
| 24 | `SYS_SHARED_MAP` | rdi=cap slot | user VA |
| 27 | `SYS_PUTS` | rdi=ptr to NUL-terminated string | 0 |
| 32 | `SYS_CAP_FIND` | rdi=kind tag, rsi=id (u64::MAX=any) | slot |
| 33 | `SYS_CAP_LAST` | — | slot of last received transferred cap |
| 34 | `SYS_SEND_CAPS` | rdi=ep, rsi=word, rdx=slot array ptr, rcx=count | 0 |
| 40 | `SYS_DEVICE_MAP` | rdi=Device cap slot | MMIO user VA |
| 41 | `SYS_SHARED_PHYS` | rdi=SharedPage cap slot | physical addr |
| 42 | `SYS_PLATFORM_DEVICE` | rdi=virtio-mmio slot | Device cap slot |
| 50 | `SYS_SPAWN` | rdi=ELF ptr, rsi=len | child tid |
| 51 | `SYS_WAIT` | rdi=child tid | exit code |
| 52 | `SYS_YIELD` | — | 0 |
| 53 | `SYS_SLEEP` | rdi=ticks | 0 |
| 60 | `SYS_REGION_CREATE` | rdi=pages | SharedRegion cap slot |
| 61 | `SYS_REGION_MAP` | rdi=region cap slot | user VA |
| 62 | `SYS_REGION_PHYS` | rdi=region cap slot | physical base |
| 70 | `SYS_NOTIFY` | rdi=Notification cap slot | 0 |
| 71 | `SYS_WAIT_NOTIFY` | rdi=Notification cap slot | 0 (after signaled) |
| 72 | `SYS_IRQ_BIND` | rdi=notif slot, rsi=irq | 0 |
| 73 | `SYS_CAP_DERIVE` | rdi=src slot, rsi=rights | new slot |
| 74 | `SYS_CAP_REVOKE` | rdi=slot | revoked count |
| 75 | `SYS_CAP_COPY` | rdi=src slot, rsi=target tid, rdx=rights | new slot in target |

Reserved (self-test only, not for user programs): 23 `SYS_TOPO_APPLY`,
28 `SYS_TOPO_SWITCH`, 29 `SYS_TOPO_ROLLBACK`, 12 `SYS_GRANT`.

## Rights (bitmask)

`READ=1, WRITE=2, GRANT=4, SEND=8, RECV=16`. `derive`/`copy` can never amplify
rights; `revoke` is recursive over the derivation subtree.

## Object kinds (`ObjKind`)

- `Endpoint(id)` — synchronous rendezvous IPC endpoint.
- `SharedPage(id)` — one shared frame (4 KiB), zero-copy.
- `SharedRegion(id)` — contiguous N-page region (DMA rings, big buffers).
- `Notification(id)` — wake-up primitive; may be bound to an IRQ.
- `Device(id)` — a device MMIO window (ring-3 driver maps it via `SYS_DEVICE_MAP`).
- `Block(id)`, `Net(id)` — legacy device tags (kept for compatibility).
- `ClockPage` — kernel-updated read-only time page (vDSO-style).
- `Frame(u64)` — reserved.

## Mechanisms the kernel owns (and users must not assume more)

paging, physical-frame allocator, heap, GDT/IDT/ring-3 entry, preemptive
scheduler (ring-3 time slices), blocking IPC + capability transfer, capability
table + object lifecycle (mint/derive/copy/revoke/destroy), clock/PIT, ACPI
enumeration, and the `SYS_SPAWN` static-ELF loader. **No device drivers.**

## Known follow-ups (additive, non-breaking)

- Application-processor execution (the LAPIC/ACPI/trampoline are in place; APs
  reach long mode, but per-CPU GDT/IDT and preemption across cores are pending;
  the kernel runs the BSP today).
- Multi-page IPC capability batching beyond `MAX_XFER_CAPS`.
