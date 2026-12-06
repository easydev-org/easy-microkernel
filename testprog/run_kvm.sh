#!/usr/bin/env bash
# Boot easyos under KVM with a socket-netdev peer that answers ARP, so virtio-net
# RX is verified deterministically (a real inbound frame). KVM is required.
set -euo pipefail
cd "$(dirname "$0")/.."   # repo root

OUT=build
DISK="$OUT/disk.img"
PORT="${EASYOS_NET_PORT:-34567}"

if [[ ! -r /dev/kvm ]] || [[ ! -w /dev/kvm ]]; then
  # Try to fix permissions (GitHub runners expose /dev/kvm as root:kvm 0660).
  sudo chmod 666 /dev/kvm 2>/dev/null || true
fi
if [[ ! -r /dev/kvm ]] || [[ ! -w /dev/kvm ]]; then
  echo "ERROR: /dev/kvm not accessible; easyos requires KVM (no TCG)." >&2
  echo "  On GitHub runners: add the kvm4all udev rule, or run 'sudo chmod 666 /dev/kvm'." >&2
  echo "  In this sandbox: run inside the privileged 'kvmdev' pod (hostPath /dev/kvm)." >&2
  exit 1
fi

python3 testprog/mkdisk.py "$DISK" >/dev/null

# Start the ARP-reply peer in the background.
python3 testprog/netpeer.py "$PORT" >/tmp/easyos_peer.log 2>&1 &
PEER=$!
sleep 0.7

cleanup() { kill "$PEER" 2>/dev/null || true; }
trap cleanup EXIT

# qemu connects to the peer as a socket netdev client.
qemu-system-x86_64 \
  -machine microvm,accel=kvm -cpu host -smp 4 \
  -m 256M -nographic -no-reboot -serial mon:stdio \
  -drive id=hd0,file="$DISK",if=none,format=raw \
  -device virtio-blk-device,drive=hd0 \
  -netdev socket,id=n0,connect=127.0.0.1:"$PORT" \
  -device virtio-net-device,netdev=n0 \
  -kernel "$OUT/kernel.elf"
