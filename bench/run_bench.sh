#!/usr/bin/env bash
# Multi-core IPC benchmark for easyos + same-host seL4-SMP comparison.
#
# Runs the in-kernel mcbench (3 concurrent independent Call+ReplyRecv pairs, one
# per AP core) and, if present, the patched seL4 SMP benchmark (bench/sel4smp/),
# then prints per-pair cycles/op for both so they can be compared like-for-like.
#
# IMPORTANT: pin qemu to distinct physical cores (default "-c 0,2,4,6"). Without
# pinning, two of the guest's vCPUs can land on the two SMT threads of one physical
# core (or straddle NUMA) and throughput halves nondeterministically (~2500 ->
# ~5000 cycles/op) — a placement artifact, not the kernel.
set -u
cd "$(dirname "$0")/.."
ROOT=$(pwd)
CPUS=${BENCH_CPUS:-0,2,4,6}
ROUNDS=${BENCH_ROUNDS:-3}

say() { printf '%s\n' "$*"; }

# ---- easyos kernel ----
say "== building easyos =="
./build.sh >/dev/null 2>&1 || { say "BUILD FAILED"; exit 1; }
python3 testprog/mkdisk.py build/disk.img >/dev/null 2>&1 || true

# ---- seL4 SMP (optional) ----
SEL4_K=bench/sel4smp/kernel-smp4-x86_64-pc99
SEL4_I=bench/sel4smp/sel4benchapp-image-x86_64-pc99

say ""
say "== easyos 3-pair mcbench (pinned -c $CPUS) =="
EO_ALL=""
for r in $(seq 1 "$ROUNDS"); do
  pkill -9 qemu-system-x86_64 2>/dev/null; sleep 3
  python3 testprog/mkdisk.py build/disk.img >/dev/null 2>&1 || true
  out=$(timeout 60 taskset -c "$CPUS" qemu-system-x86_64 \
          -machine microvm,accel=kvm -cpu host -smp 4 -m 256M -nographic -no-reboot \
          -drive id=hd0,file=build/disk.img,if=none,format=raw \
          -device virtio-blk-device,drive=hd0 \
          -kernel build/kernel.elf 2>/dev/null | tr -d '\r' | grep -aE "mcpair core=|call\+replyrecv@core1")
  single=$(printf '%s\n' "$out" | grep -a "@core1" | grep -aoE 'cycles/op=[0-9]+' | grep -oE '[0-9]+' | head -1)
  triple=$(printf '%s\n' "$out" | grep -a "mcpair core=" | grep -aoE 'cycles/op=[0-9]+' | grep -oE '[0-9]+' | sort -n | sed -n 2p)
  say "  round $r: single=$single  3pair_median=$triple"
  [ -n "$triple" ] && EO_ALL="$EO_ALL $triple"
done

median() { printf '%s\n' "$@" | tr ' ' '\n' | grep -E '^[0-9]+$' | sort -n | awk '{a[NR]=$1} END{if(NR==0)print "NA"; else print a[int((NR+1)/2)]}'; }
EO_MED=$(median $EO_ALL)
say "  easyos 3-pair median over $ROUNDS rounds: $EO_MED cycles/op"

if [ -f "$SEL4_K" ] && [ -f "$SEL4_I" ]; then
  say ""
  say "== seL4-SMP 3-pair (pinned -c $CPUS) =="
  S4_ALL=""
  for r in $(seq 1 "$ROUNDS"); do
    pkill -9 qemu-system-x86_64 2>/dev/null; sleep 2
    blob=$(timeout 90 taskset -c "$CPUS" qemu-system-x86_64 \
             -machine q35,accel=kvm -cpu host -smp 4 -m 2G -nographic \
             -kernel "$SEL4_K" -initrd "$SEL4_I" 2>/dev/null \
             | tr -d '\n' | grep -aoE 'JSON OUTPUT.*END JSON' || true)
    v=$(printf '%s' "$blob" | python3 -c '
import sys,re,json
t=sys.stdin.read()
m=re.search(r'"'"'JSON OUTPUT(.*?)END JSON'"'"', t, re.S)
if not m: print(""); raise SystemExit
b=m.group(1); a=b.find("["); c=b.rfind("]")
d=json.loads(b[a:c+1])
for x in d[0]["Results"]:
    if x["Cores"]==3 and x["Mean"]>0: print(int(round(x["Mean"])))
' 2>/dev/null)
    say "  round $r: 3pair=$v"
    [ -n "$v" ] && S4_ALL="$S4_ALL $v"
  done
  S4_MED=$(median $S4_ALL)
  say "  seL4-SMP 3-pair median over $ROUNDS rounds: $S4_MED cycles/op"
  say ""
  say "== RESULT (per-pair cycles/op, 3 concurrent pairs, same host) =="
  say "  easyos   : $EO_MED"
  say "  seL4-SMP : $S4_MED"
  if [ "$EO_MED" != "NA" ] && [ "$S4_MED" != "NA" ]; then
    python3 -c "e=$EO_MED; s=$S4_MED; print(f'  easyos is {s/e:.2f}x the throughput of seL4-SMP ({e} vs {s} cycles/op)')"
  fi
else
  say ""
  say "(seL4 SMP prebuilt not present under bench/sel4smp/; skipping comparison)"
fi
