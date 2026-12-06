#!/usr/bin/env python3
"""TCP peer for qemu -netdev socket. Reads length-prefixed Ethernet frames and,
on receiving an ARP request for 10.0.2.2, replies with an ARP reply. This gives
the guest a deterministic inbound frame so virtio-net RX can be verified.

qemu socket netdev framing: 4-byte big-endian length, then the frame bytes.
"""
import socket, struct, sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 12340

def arp_reply(req: bytes) -> bytes:
    # req: 14B eth + 28B arp. Build a reply back to the sender.
    if len(req) < 42:
        return b""
    sender_mac = req[22:28]      # requester's MAC (our guest)
    sender_ip = req[28:32]       # requester's IP
    our_mac = bytes.fromhex("52 54 00 aa bb cc")   # peer's MAC
    our_ip = bytes([10, 0, 2, 2])                   # gateway IP
    eth = sender_mac + our_mac + b"\x08\x06"
    arp = struct.pack(">HHBBH", 1, 0x0800, 6, 4, 2)  # reply
    arp += our_mac + our_ip + sender_mac + sender_ip
    return eth + arp

def main():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", PORT))
    s.listen(1)
    print(f"peer listening on {PORT}", flush=True)
    conn, _ = s.accept()
    print("peer: connected", flush=True)
    buf = b""
    while True:
        data = conn.recv(65536)
        if not data:
            break
        buf += data
        while len(buf) >= 4:
            n = struct.unpack(">I", buf[:4])[0]
            if len(buf) < 4 + n:
                break
            frame = buf[4:4+n]
            buf = buf[4+n:]
            et = struct.unpack(">H", frame[12:14])[0] if len(frame) >= 14 else 0
            op = struct.unpack(">H", frame[20:22])[0] if len(frame) >= 22 else 0
            if et == 0x0806 and op == 1:
                rep = arp_reply(frame)
                conn.sendall(struct.pack(">I", len(rep)) + rep)
                print(f"peer: replied ARP ({len(rep)}B)", flush=True)

if __name__ == "__main__":
    main()
