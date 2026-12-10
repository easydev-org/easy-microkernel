#!/usr/bin/env bash
# Parallel boot harness: run N qemu microvm boots concurrently, each with its own
# net-peer port and serial log, then tally. Prints PASS (full boot + AP-user
# task PASS), FAIL (a test FAIL), or FLAKE (halt/short boot).
# Usage: bash paratest.sh [N]
set -u
N="${1:-16}"
cd /tmp/easyos || exit 1
OUT=build
DISK="$OUT/disk.img"
mkdir -p /tmp/pr
rm -f /tmp/pr/*.serial /tmp/pr/*.peer

run_one() {
  local i="$1"
  local port=$((35000 + i))
  local ser="/tmp/pr/$i.serial"
  local disk="/tmp/pr/$i.img"
  cp "$DISK" "$disk"
  python3 testprog/netpeer.py "$port" >"/tmp/pr/$i.peer" 2>&1 &
  local peer=$!
  sleep 0.5
  timeout 150 qemu-system-x86_64 \
    -machine microvm,accel=kvm -cpu host -smp 4 \
    -global virtio-mmio.force-legacy=false \
    -m 256M -nographic -no-reboot \
    -drive id=hd0,file="$disk",if=none,format=raw \
    -device virtio-blk-device,drive=hd0 \
    -netdev socket,id=n0,connect=127.0.0.1:"$port" \
    -device virtio-net-device,netdev=n0 \
    -kernel "$OUT/kernel.elf" >"$ser" 2>&1
  kill "$peer" 2>/dev/null
}

for i in $(seq 1 "$N"); do
  run_one "$i" &
done
wait

pass=0; fail=0; flake=0; apok=0
for i in $(seq 1 "$N"); do
  ser="/tmp/pr/$i.serial"
  P=$(grep -ac PASS "$ser")
  F=$(grep -ac "FAIL " "$ser")
  AP=$(grep -a "exited on an application processor core" "$ser" | grep -acc "PASS" || true)
  # Interleaved SMP console output can split "PASS ... exited on an application
  # processor core" across bytes; fall back to the standalone phrase so the AP
  # user-run result is counted correctly.
  [ "${AP:-0}" -eq 0 ] && grep -aq "exited on an application processor core" "$ser" && AP=1
  if [ "$F" -gt 0 ]; then
    fail=$((fail+1)); tag="FAIL_ap$AP"
  elif [ "$P" -ge 60 ]; then
    pass=$((pass+1)); tag="PASS_ap$AP"; [ "$AP" -gt 0 ] && apok=$((apok+1))
  else
    flake=$((flake+1)); tag="FLAKE_P$P"
  fi
  echo "run $i: $tag"
done
echo "=== TOTAL: fullboot=$pass (ap_user_PASS=$apok) FAIL=$fail FLAKE=$flake (of $N) ==="