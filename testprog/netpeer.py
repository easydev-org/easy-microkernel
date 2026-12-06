#!/usr/bin/env python3
"""Socket-netdev peer for qemu: injects ARP replies so the guest's virtio-net RX
receives a real inbound frame (verifies RX deterministically).

qemu socket netdev framing: 4-byte big-endian length, then the Ethernet frame.

It connects/listens depending on ARG; here it listens and qemu connects.
Repeatedly sends an ARP reply (10.0.2.2 -> 10.0.2.15) so whichever moment the
guest reaches its network test, a reply is waiting in the RX ring.
"""
import socket, struct, time, sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 34567

def arp_reply() -> bytes:
    guest = bytes.fromhex("52 54 00 12 34 56")   # guest MAC
    peer = bytes.fromhex("52 54 00 aa bb cc")    # peer MAC
    gip = bytes([10, 0, 2, 15])
    pip = bytes([10, 0, 2, 2])
    eth = guest + peer + b"\x08\x06"
    arp = struct.pack(">HHBBH", 1, 0x0800, 6, 4, 2)  # reply
    arp += peer + pip + guest + gip
    return eth + arp

def main():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", PORT))
    s.listen(1)
    print(f"peer listening on {PORT}", flush=True)
    conn, _ = s.accept()
    print("peer: connected", flush=True)
    frame = arp_reply()
    end = time.time() + 120
    n = 0
    while time.time() < end:
        try:
            conn.sendall(struct.pack(">I", len(frame)) + frame)
            n += 1
        except Exception as e:
            print("peer: send err", e, flush=True)
            break
        time.sleep(0.2)
    print(f"peer: sent {n} replies", flush=True)

if __name__ == "__main__":
    main()
