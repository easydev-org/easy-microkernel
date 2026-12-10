//! Minimal flattened-device-tree (FDT / DTB) parser — device-tree-driven platform
//! configuration. On ARM/RISC-V (and qemu `-machine virt`) the bootloader passes a
//! DTB describing the machine: memory, CPUs, and device-mmio buses (e.g.
//! `compatible = "virtio,mmio"` with `reg = <base size>`). This module parses the
//! FDT structure block to enumerate such device windows, so the kernel can hand a
//! ring-3 driver a Device capability for a discovered slot instead of relying on a
//! build-time constant.
//!
//! On the x86 microvm target there is no DTB (it uses ACPI/PVH), so `platform.rs`
//! falls back to its fixed window + MMIO probing; this parser is the mechanism for
//! DTB platforms and is exercised by a synthetic-DTB test.

#![allow(dead_code)]

/// A device node discovered from the tree.
#[derive(Clone, Copy)]
pub struct FdtNode {
    /// `compatible` string matched, packed as [u8;32] + len for no_std friendliness.
    pub compatible: [u8; 32],
    pub compat_len: usize,
    /// reg[0]: base address.
    pub base: u64,
    /// reg[0]: size.
    pub size: u64,
    /// interrupt number (GSI / irq line) from the `interrupts` property, or
    /// 0xFFFF_FFFF if the node has none.
    pub irq: u32,
}

impl FdtNode {
    pub fn compatible_is(&self, s: &str) -> bool {
        let b = s.as_bytes();
        // The FDT `compatible` value is NUL-terminated; strip the trailing NUL
        // before comparing to the requested (NUL-less) string.
        let mut len = self.compat_len;
        while len > 0 && self.compatible[len - 1] == 0 {
            len -= 1;
        }
        b.len() == len && &self.compatible[..len] == b
    }
}

const FDT_MAGIC: u32 = 0xd00d_feed;

fn be32(b: &[u8], off: usize) -> u32 {
    ((b[off] as u32) << 24)
        | ((b[off + 1] as u32) << 16)
        | ((b[off + 2] as u32) << 8)
        | (b[off + 3] as u32)
}

fn align4(x: usize) -> usize {
    (x + 3) & !3
}

/// Parse the FDT and collect nodes whose `compatible` equals `want`, returning
/// their reg[0] (base,size). `out` receives up to `out.len()` nodes; returns the
/// number found. Returns 0 if the blob is not a valid FDT.
pub fn find_compatible(dtb: &[u8], want: &str, out: &mut [FdtNode]) -> usize {
    if dtb.len() < 40 || be32(dtb, 0) != FDT_MAGIC {
        return 0;
    }
    let off_struct = be32(dtb, 8) as usize;
    let off_strings = be32(dtb, 12) as usize;
    let total = be32(dtb, 4) as usize;
    if off_struct >= dtb.len() || total > dtb.len() || off_strings >= dtb.len() {
        return 0;
    }

    let mut found = 0usize;
    // Per-node scratch: current compatible string + reg base/size (from this node).
    let mut compat: [u8; 32] = [0; 32];
    let mut compat_len = 0usize;
    let mut base = 0u64;
    let mut size = 0u64;
    let mut have_reg = false;
    let mut irq: u32 = 0xFFFF_FFFF;

    let mut p = off_struct;
    let end = off_struct + (total - off_struct).min(dtb.len() - off_struct);
    while p + 4 <= end && found < out.len() {
        let token = be32(dtb, p);
        p += 4;
        match token {
            0x0000_0001 => {
                // FDT_BEGIN_NODE: name (NUL-terminated, 4-aligned); reset node state.
                compat_len = 0;
                have_reg = false;
                base = 0;
                size = 0;
                irq = 0xFFFF_FFFF;
                // skip name
                let mut q = p;
                while q < end && dtb[q] != 0 {
                    q += 1;
                }
                p = align4(q + 1 - off_struct) + off_struct;
            }
            0x0000_0003 => {
                // FDT_PROP: len, nameoff, then value.
                if p + 8 > end {
                    break;
                }
                let plen = be32(dtb, p) as usize;
                let nameoff = be32(dtb, p + 4) as usize;
                let val = p + 8;
                if val + plen > end {
                    break;
                }
                // property name from strings block
                let name = prop_name(dtb, off_strings, nameoff);
                if name == b"compatible" {
                    let n = plen.min(32);
                    compat[..n].copy_from_slice(&dtb[val..val + n]);
                    compat_len = n;
                } else if name == b"interrupts" && plen >= 4 {
                    // virtio-mmio: interrupts = <gsi flags> (be32 cells)
                    irq = be32(dtb, val);
                } else if name == b"reg" && plen >= 16 {
                    // 2 cells base + 2 cells size (assume #address-cells=2/#size-cells=2)
                    base = ((be32(dtb, val) as u64) << 32) | be32(dtb, val + 4) as u64;
                    size = ((be32(dtb, val + 8) as u64) << 32) | be32(dtb, val + 12) as u64;
                    have_reg = true;
                }
                p = align4(val + plen - off_struct) + off_struct;
            }
            0x0000_0002 => {
                // FDT_END_NODE: if this node matched `want` and has a reg, record it.
                if have_reg && compat_len > 0 {
                    let mut tmp = FdtNode { compatible: [0; 32], compat_len, base, size, irq };
                    tmp.compatible[..compat_len].copy_from_slice(&compat[..compat_len]);
                    if tmp.compatible_is(want) {
                        out[found] = tmp;
                        found += 1;
                    }
                }
                have_reg = false;
                compat_len = 0;
            }
            0x0000_0004 => break, // FDT_END
            0x0000_0009 => break, // FDT_NOP
            _ => break,           // malformed
        }
    }
    found
}

fn prop_name<'a>(dtb: &'a [u8], off_strings: usize, nameoff: usize) -> &'a [u8] {
    let start = off_strings + nameoff;
    if start >= dtb.len() {
        return b"";
    }
    let mut e = start;
    while e < dtb.len() && dtb[e] != 0 {
        e += 1;
    }
    &dtb[start..e]
}
