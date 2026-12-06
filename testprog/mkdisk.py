#!/usr/bin/env python3
"""Build a 1 MiB disk image with a tiny easyfs layout.

Sector 0 (superblock + file table):
  [0:8]   magic "EASYFS01"
  [8:16]  file count (u64 LE)
  [16:]   file entries, 64 bytes each:
            name[32]            zero-padded ascii
            data_sector  (u64)  at +32
            length       (u64)  at +40

Each file's bytes live at its own sector (512 bytes max), starting at sector 1.
"""
import struct, sys

FILES = [
    ("welcome.txt", b"hello from easyos fs\n"),
    ("caps.txt", b"capability filesystem\n"),
    ("zerocopy.txt", b"zero-copy data plane\n"),
]

SECTOR = 512
def main(path):
    data = bytearray(SECTOR)  # sector 0
    data[0:8] = b"EASYFS01"
    struct.pack_into("<Q", data, 8, len(FILES))
    img = bytearray(SECTOR)
    img[0:SECTOR] = data
    for i, (name, content) in enumerate(FILES):
        entry = bytearray(64)
        nb = name.encode()[:31]
        entry[0:len(nb)] = nb
        struct.pack_into("<Q", entry, 32, i + 1)      # data sector
        struct.pack_into("<Q", entry, 40, len(content))
        base = 16 + i * 64
        img[base:base+64] = entry
    # Write file data at sectors 1..
    for i, (name, content) in enumerate(FILES):
        assert len(content) <= SECTOR
        off = (i + 1) * SECTOR
        need = off + SECTOR
        if len(img) < need:
            img.extend(b"\x00" * (need - len(img)))
        img[off:off+len(content)] = content
    # Pad to 1 MiB.
    if len(img) < 1024*1024:
        img.extend(b"\x00" * (1024*1024 - len(img)))
    with open(path, "wb") as f:
        f.write(img)
    print(f"wrote {path}: {len(img)} bytes, {len(FILES)} files")

if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "build/disk.img")
