#!/usr/bin/env bash
# Build the M2 Rust microkernel and (optionally) boot it on qemu -machine microvm.
set -euo pipefail

cd "$(dirname "$0")"
export PATH=/root/.cargo/bin:$PATH

OUT=build
mkdir -p "$OUT"

echo "[build] building embedded test server ELF"
./testprog/build.sh >/dev/null
cp testprog/build/hello_elf.o "$OUT/hello_elf.o"
cp testprog/build/dynprog_elf.o "$OUT/dynprog_elf.o"
cp testprog/build/user_elf.o "$OUT/user_elf.o"
cp testprog/build/sender_elf.o "$OUT/sender_elf.o"
cp testprog/build/receiver_elf.o "$OUT/receiver_elf.o"
cp testprog/build/spinner_elf.o "$OUT/spinner_elf.o"
cp testprog/build/clockclient_elf.o "$OUT/clockclient_elf.o"
cp testprog/build/randomsrv_elf.o "$OUT/randomsrv_elf.o"
cp testprog/build/randomcli_elf.o "$OUT/randomcli_elf.o"
cp testprog/build/objectdemo_elf.o "$OUT/objectdemo_elf.o"
cp testprog/build/topoclient_elf.o "$OUT/topoclient_elf.o"
cp testprog/build/shmwriter_elf.o "$OUT/shmwriter_elf.o"
cp testprog/build/shmreader_elf.o "$OUT/shmreader_elf.o"
cp testprog/build/fsserver_elf.o "$OUT/fsserver_elf.o"
cp testprog/build/fsclient_elf.o "$OUT/fsclient_elf.o"
cp testprog/build/shell_elf.o "$OUT/shell_elf.o"
cp testprog/build/blockserver_elf.o "$OUT/blockserver_elf.o"
cp testprog/build/blkclient_elf.o "$OUT/blkclient_elf.o"
cp testprog/build/fsdisk_elf.o "$OUT/fsdisk_elf.o"
cp testprog/build/fsdiskclient_elf.o "$OUT/fsdiskclient_elf.o"
cp testprog/build/memfs_elf.o "$OUT/memfs_elf.o"
cp testprog/build/mountdemo_elf.o "$OUT/mountdemo_elf.o"
cp testprog/build/mountsrv_elf.o "$OUT/mountsrv_elf.o"
cp testprog/build/mountclient_elf.o "$OUT/mountclient_elf.o"
cp testprog/build/blkwrite_elf.o "$OUT/blkwrite_elf.o"
cp testprog/build/fswrite_elf.o "$OUT/fswrite_elf.o"
cp testprog/build/fswriteclient_elf.o "$OUT/fswriteclient_elf.o"
cp testprog/build/shell2_elf.o "$OUT/shell2_elf.o"
cp testprog/build/netserver_elf.o "$OUT/netserver_elf.o"
cp testprog/build/netclient_elf.o "$OUT/netclient_elf.o"

echo "[build] assembling boot.S and interrupts.S"
as --64 -o "$OUT/boot.o" boot.S
as --64 -o "$OUT/interrupts.o" interrupts.S

echo "[build] compiling + linking kernel (no_std, x86_64-unknown-none)"
rustc \
  --edition 2021 \
  --target x86_64-unknown-none \
  -C panic=abort \
  -C relocation-model=static \
  -C link-arg=-Tlink.ld \
  -C link-arg=-nostdlib \
  -C link-arg="-zmax-page-size=0x1000" \
  -C link-arg="$OUT/boot.o" \
  -C link-arg="$OUT/interrupts.o" \
  -C link-arg="$OUT/hello_elf.o" \
  -C link-arg="$OUT/dynprog_elf.o" \
  -C link-arg="$OUT/user_elf.o" \
  -C link-arg="$OUT/sender_elf.o" \
  -C link-arg="$OUT/receiver_elf.o" \
  -C link-arg="$OUT/spinner_elf.o" \
  -C link-arg="$OUT/clockclient_elf.o" \
  -C link-arg="$OUT/randomsrv_elf.o" \
  -C link-arg="$OUT/randomcli_elf.o" \
  -C link-arg="$OUT/objectdemo_elf.o" \
  -C link-arg="$OUT/topoclient_elf.o" \
  -C link-arg="$OUT/shmwriter_elf.o" \
  -C link-arg="$OUT/shmreader_elf.o" \
  -C link-arg="$OUT/fsserver_elf.o" \
  -C link-arg="$OUT/fsclient_elf.o" \
  -C link-arg="$OUT/shell_elf.o" \
  -C link-arg="$OUT/blockserver_elf.o" \
  -C link-arg="$OUT/blkclient_elf.o" \
  -C link-arg="$OUT/fsdisk_elf.o" \
  -C link-arg="$OUT/fsdiskclient_elf.o" \
  -C link-arg="$OUT/memfs_elf.o" \
  -C link-arg="$OUT/mountdemo_elf.o" \
  -C link-arg="$OUT/mountsrv_elf.o" \
  -C link-arg="$OUT/mountclient_elf.o" \
  -C link-arg="$OUT/blkwrite_elf.o" \
  -C link-arg="$OUT/fswrite_elf.o" \
  -C link-arg="$OUT/fswriteclient_elf.o" \
  -C link-arg="$OUT/shell2_elf.o" \
  -C link-arg="$OUT/netserver_elf.o" \
  -C link-arg="$OUT/netclient_elf.o" \
  -o "$OUT/kernel.elf" \
  src/main.rs

echo "[build] done: $OUT/kernel.elf"
ls -l "$OUT/kernel.elf"
file "$OUT/kernel.elf" 2>/dev/null || true

if [[ "${1:-}" == "run" ]]; then
  echo "[run] preparing easyfs disk image"
  DISK="$OUT/disk.img"
  python3 testprog/mkdisk.py "$DISK" >/dev/null
  # KVM is required; refuse to fall back to TCG.
  if [[ ! -r /dev/kvm ]]; then
    echo "[run] ERROR: /dev/kvm not available — refusing to run under TCG." >&2
    echo "[run] Run inside a KVM-enabled sandbox (e.g. kubectl exec into the kvmdev pod)." >&2
    exit 1
  fi
  echo "[run] qemu -machine microvm,accel=kvm"
  timeout 60 qemu-system-x86_64 \
    -machine microvm,accel=kvm -cpu host \
    -m 256M \
    -nographic \
    -no-reboot \
    -serial mon:stdio \
    -drive id=hd0,file="$DISK",if=none,format=raw \
    -device virtio-blk-device,drive=hd0 \
    -netdev user,id=n0 -device virtio-net-device,netdev=n0 \
    -kernel "$OUT/kernel.elf" 2>&1 | head -200
fi
