#!/usr/bin/env bash
# Reproducible micro-benchmark: our kernel vs a Linux reference, SAME host, SAME
# QEMU, SAME -cpu model. Measures basic operations in cycles (rdtsc):
#   - syscall round-trip (cheapest syscall)
#   - IPC round-trip (our endpoint send/recv  vs  Linux pipe write+read)
#   - context switch (our yield ping-pong)
#
# Our side: numbers are printed by the kernel's own in-guest rdtsc benchmark
#   (isolated rounds; see src/main.rs "cycles/op" lines).
# Linux side: a static binary (testprog/linuxbench.c) is injected into a Debian
#   qcow2 and run at boot via a systemd oneshot unit; it prints
#   "EASYOS_LINUX_BENCH syscall_getpid=<> pipe_roundtrip=<>".
#
# Usage: bash testprog/bench_compare.sh <our-kernel.elf> <debian.qcow2> [cpu]
# Requires: qemu-system-x86_64, /dev/kvm, root (for qemu-nbd injection).
set -u
OUR_KERNEL="${1:?our kernel.elf}"
DEBIAN="${2:?debian.qcow2}"
CPU="${3:-host}"
WORK=/tmp/benchcmp
mkdir -p "$WORK/easyos/build"
cd /tmp/easyos 2>/dev/null || cd "$(dirname "$0")/.."

echo "=== [1/3] Our kernel (cpu=$CPU) ==="
cp "$OUR_KERNEL" "$WORK/easyos/build/kernel.elf"
python3 testprog/mkdisk.py "$WORK/easyos/build/disk.img" >/dev/null
PORT=$((39000 + RANDOM % 500))
python3 testprog/netpeer.py "$PORT" >/dev/null 2>&1 &
PEER=$!; sleep 0.5
timeout 90 qemu-system-x86_64 -machine microvm,accel=kvm -cpu "$CPU" -smp 4 -m 256M -nographic -no-reboot \
  -drive id=hd0,file="$WORK/easyos/build/disk.img",if=none,format=raw -device virtio-blk-device,drive=hd0 \
  -netdev socket,id=n0,connect=127.0.0.1:"$PORT" -device virtio-net-device,netdev=n0 \
  -kernel "$WORK/easyos/build/kernel.elf" >"$WORK/ours.log" 2>&1
kill $PEER 2>/dev/null
OUR_SYS=$(grep -a "syscall ping" "$WORK/ours.log" | sed -E 's/.*entry-only\)=([0-9]+).*/\1/')
OUR_IPC=$(grep -a "ipc round-trip cycles/op=" "$WORK/ours.log" | sed -E 's/.*=([0-9]+).*/\1/')
OUR_SW=$(grep -a "switch-only cycles/op=" "$WORK/ours.log" | sed -E 's/.*=([0-9]+).*/\1/')
OUR_POSIX=$(grep -a "posix open+read+close cycles/op=" "$WORK/ours.log" | sed -E 's/.*=([0-9]+).*/\1/')
echo "  our: syscall=$OUR_SYS switch=$OUR_SW ipc=$OUR_IPC   (boot: P=$(grep -ac PASS "$WORK/ours.log"))"

echo "=== [2/3] Linux reference: inject static benchmark into Debian qcow2 ==="
gcc -O2 -static -o "$WORK/linuxbench" testprog/linuxbench.c
cp "$DEBIAN" "$WORK/debian.qcow2"
qemu-nbd --disconnect /dev/nbd0 2>/dev/null || true; sleep 1
qemu-nbd --connect=/dev/nbd0 "$WORK/debian.qcow2"; sleep 2
[ -b /dev/nbd0p1 ] || mknod /dev/nbd0p1 b 43 1
mkdir -p "$WORK/mnt"; mount /dev/nbd0p1 "$WORK/mnt"
cp "$WORK/linuxbench" "$WORK/mnt/usr/local/bin/linuxbench"; chmod +x "$WORK/mnt/usr/local/bin/linuxbench"
cat > "$WORK/mnt/etc/systemd/system/bench.service" <<EOF
[Unit]
Description=bench
After=multi-user.target
[Service]
Type=oneshot
ExecStart=/usr/local/bin/linuxbench
StandardOutput=journal+console
[Install]
WantedBy=multi-user.target
EOF
ln -sf /etc/systemd/system/bench.service "$WORK/mnt/etc/systemd/system/multi-user.target.wants/bench.service"
umount "$WORK/mnt"; qemu-nbd --disconnect /dev/nbd0

echo "=== [3/3] Linux reference boot (cpu=$CPU) ==="
timeout 90 qemu-system-x86_64 -machine q35,accel=kvm -cpu "$CPU" -m 1G -smp 2 -nographic -no-reboot \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=/usr/share/OVMF/OVMF_VARS_4M.fd \
  -drive id=hd0,file="$WORK/debian.qcow2",if=none,format=qcow2 -device virtio-blk-pci,drive=hd0 \
  -serial mon:stdio >"$WORK/linux.log" 2>&1
LIN=$(grep -a "EASYOS_LINUX_BENCH" "$WORK/linux.log" | head -1)
LIN_SYS=$(echo "$LIN" | sed -E 's/.*syscall_getpid=([0-9]+).*/\1/')
LIN_IPC=$(echo "$LIN" | sed -E 's/.*pipe_roundtrip=([0-9]+).*/\1/')
LIN_OPEN=$(echo "$LIN" | sed -E 's/.*open_read_close=([0-9]+).*/\1/')

echo
echo "================ RESULT (cycles/op, cpu=$CPU) ================"
printf "%-16s %14s %14s\n" "operation" "easyos" "linux-6.12"
printf "%-16s %14s %14s\n" "syscall rt" "$OUR_SYS" "$LIN_SYS"
printf "%-16s %14s %14s\n" "IPC rt"     "$OUR_IPC" "$LIN_IPC"
printf "%-16s %14s %14s\n" "ctx switch" "$OUR_SW"  "(in pipe)"
printf "%-16s %14s %14s\n" "posix open+rd+cl" "$OUR_POSIX" "$LIN_OPEN"
echo "note: our IPC = endpoint send/recv; linux IPC = pipe write+read round-trip."