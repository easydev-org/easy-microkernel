//! virtio-mmio (legacy v1) block device — minimal polled driver.
//!
//! QEMU `-machine microvm` exposes virtio-mmio transports at 0xfeb00000, one per
//! 0x200-byte slot. With `-device virtio-blk-device` the block device lands on
//! one of them. We work in the bootstrap identity map, so virtual == physical for
//! every buffer (descriptor tables, rings, request buffers are all low memory).

use crate::pmm;
use crate::serial;

pub const MMIO_BASE: u64 = 0xfeb0_0000;
pub const MMIO_STRIDE: u64 = 0x200;
pub const MMIO_SLOTS: u64 = 32;

// virtio-mmio register offsets (legacy v1).
const MAGIC: u64 = 0x000;
const VERSION: u64 = 0x004;
const DEVICE_ID: u64 = 0x008;
const DEVICE_FEATURES: u64 = 0x010;
const DEVICE_FEATURES_SEL: u64 = 0x014;
const DRIVER_FEATURES: u64 = 0x020;
const DRIVER_FEATURES_SEL: u64 = 0x024;
// LEGACY (v1) virtio-mmio layout, confirmed by dumping registers:
//   0x030 QueueSel, 0x034 QueueNumMax (=0x400), 0x038 QueueNum, 0x03c QueueAlign,
//   0x040 QueuePFN, 0x050 QueueNotify, 0x060 InterruptStatus, 0x064 InterruptACK,
//   0x070 Status, 0x100 device config (capacity).
const QUEUE_SEL: u64 = 0x030;
const QUEUE_NUM_MAX: u64 = 0x034;
const QUEUE_NUM: u64 = 0x038;
const QUEUE_ALIGN: u64 = 0x03c;
const QUEUE_PFN: u64 = 0x040;
const QUEUE_NOTIFY: u64 = 0x050;
const INTERRUPT_STATUS: u64 = 0x060;
const INTERRUPT_ACK: u64 = 0x064;
const STATUS: u64 = 0x070;
const GUEST_PAGE_SIZE: u64 = 0x028;

const VIRTIO_MAGIC: u32 = 0x7472_6976; // "virt"
const DEV_BLOCK: u32 = 2;
const DEV_NET: u32 = 1;

// Status bits.
const S_ACK: u32 = 1;
const S_DRIVER: u32 = 2;
const S_DRIVER_OK: u32 = 4;
const S_FEATURES_OK: u32 = 8;

const DESC_F_NEXT: u16 = 1;
const DESC_F_WRITE: u16 = 2; // device writes into this buffer

#[repr(C)]
#[derive(Clone, Copy)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[inline]
fn rd(base: u64, off: u64) -> u32 {
    unsafe { core::ptr::read_volatile((base + off) as *const u32) }
}
#[inline]
fn wr(base: u64, off: u64, v: u32) {
    unsafe { core::ptr::write_volatile((base + off) as *mut u32, v) }
}
#[inline]
fn wr64(base: u64, lo_off: u64, v: u64) {
    wr(base, lo_off, v as u32);
    wr(base, lo_off + 4, (v >> 32) as u32);
}

// ---- virtio-net (legacy v1) ----

/// Find a virtio-mmio slot for a given device id. Returns MMIO base.
pub fn find_device(dev_id: u32) -> Option<u64> {
    for i in 0..MMIO_SLOTS {
        let base = MMIO_BASE + i * MMIO_STRIDE;
        if rd(base, MAGIC) == VIRTIO_MAGIC && rd(base, DEVICE_ID) == dev_id {
            return Some(base);
        }
    }
    None
}

/// Reset a virtio-net device, read and return its MAC address (6 bytes).
pub fn net_read_mac() -> Option<[u8; 6]> {
    let base = find_device(DEV_NET)?;
    unsafe {
        // Minimal init: reset, ACK, DRIVER. Enough to read config space (MAC).
        wr(base, STATUS, 0);
        wr(base, STATUS, S_ACK);
        wr(base, STATUS, S_ACK | S_DRIVER);
        // Legacy virtio-net config begins with the 6-byte MAC at 0x100.
        let mut mac = [0u8; 6];
        for i in 0..6 {
            mac[i] = core::ptr::read_volatile((base + 0x100 + i as u64) as *const u8);
        }
        Some(mac)
    }
}

/// A legacy virtio-net device with just a TX (queue 1) ring set up. Enough to
/// transmit raw Ethernet frames. (RX queue 0 is configured but not serviced yet.)
pub struct NetDev {
    base: u64,
    qnum: u16,
    tx_desc: u64,
    tx_avail: u64,
    tx_used: u64,
    tx_last: u16,
    tx_idx: u16,
    frame_buf: u64, // 2 KiB contiguous scratch for one frame + header(12B)
    // RX side
    rx_desc: u64,
    rx_avail: u64,
    rx_used: u64,
    rx_last: u16,
    rx_bufs: [u64; RX_BUFS], // physical addresses of per-descriptor 2 KiB buffers
    rx_buf_base: u64,        // contiguous allocation for all RX buffers
}

pub const RX_BUFS: usize = 8;
const RX_BUF_SZ: usize = 2048;

/// Configure one legacy virtqueue: returns (desc, avail, used, qnum).
unsafe fn setup_queue(base: u64, qsel: u32, want: u16) -> Option<(u64, u64, u64, u16)> {
    wr(base, QUEUE_SEL, qsel);
    let qmax = rd(base, QUEUE_NUM_MAX);
    if qmax == 0 {
        return None;
    }
    let qnum = core::cmp::min(qmax, want as u32) as u16;
    wr(base, QUEUE_NUM, qnum as u32);
    wr(base, QUEUE_ALIGN, 4096);
    let desc_bytes = qnum as usize * 16;
    let avail_off = desc_bytes;
    let avail_bytes = 4 + 2 * qnum as usize;
    let used_off = (avail_off + avail_bytes + 4095) & !4095;
    let used_bytes = 4 + 8 * qnum as usize;
    let total = used_off + used_bytes;
    let frames = (total + pmm::FRAME_SIZE - 1) / pmm::FRAME_SIZE;
    let qphys = pmm::alloc_contiguous(frames)?;
    core::ptr::write_bytes(qphys as *mut u8, 0, frames * pmm::FRAME_SIZE);
    wr(base, QUEUE_PFN, (qphys / 4096) as u32);
    Some((qphys, qphys + avail_off as u64, qphys + used_off as u64, qnum))
}

impl NetDev {
    pub fn init() -> Option<Self> {
        let base = find_device(DEV_NET)?;
        unsafe {
            wr(base, STATUS, 0);
            wr(base, STATUS, S_ACK);
            wr(base, STATUS, S_ACK | S_DRIVER);
            // Accept no optional features (raw mode is fine for our demo).
            let _ = rd(base, DEVICE_FEATURES);
            wr(base, DRIVER_FEATURES, 0);
            wr(base, GUEST_PAGE_SIZE, 4096);

            // RX queue 0 and TX queue 1.
            let (rd, ra, ru, rqnum) = setup_queue(base, 0, RX_BUFS as u16)?;
            let (td, ta, tu, qnum) = setup_queue(base, 1, 8)?;

            wr(base, STATUS, S_ACK | S_DRIVER | S_DRIVER_OK);

            let frame_buf = pmm::alloc_contiguous(1)?;

            // Allocate contiguous RX buffers (2 KiB each) and populate the RX
            // descriptor ring so the device can DMA received frames in.
            let total = RX_BUF_SZ * RX_BUFS;
            let frames = (total + pmm::FRAME_SIZE - 1) / pmm::FRAME_SIZE;
            let rx_buf_base = pmm::alloc_contiguous(frames)?;
            core::ptr::write_bytes(rx_buf_base as *mut u8, 0, frames * pmm::FRAME_SIZE);
            let mut rx_bufs = [0u64; RX_BUFS];
            let rd_ptr = rd as *mut Desc;
            for i in 0..rqnum as usize {
                let addr = rx_buf_base + (i * RX_BUF_SZ) as u64;
                rx_bufs[i] = addr;
                core::ptr::write_volatile(rd_ptr.add(i), Desc {
                    addr,
                    len: RX_BUF_SZ as u32,
                    flags: DESC_F_WRITE, // device writes into this buffer
                    next: 0,
                });
            }
            // Publish all RX buffers in the avail ring and notify.
            let ra_ptr = ra as *mut u16;
            for i in 0..rqnum as usize {
                core::ptr::write_volatile(ra_ptr.add(2 + i), i as u16);
            }
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            core::ptr::write_volatile(ra_ptr.add(1), rqnum);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            wr(base, QUEUE_NOTIFY, 0);

            Some(NetDev {
                base,
                qnum,
                tx_desc: td,
                tx_avail: ta,
                tx_used: tu,
                tx_last: 0,
                tx_idx: 0,
                frame_buf,
                rx_desc: rd,
                rx_avail: ra,
                rx_used: ru,
                rx_last: 0,
                rx_bufs,
                rx_buf_base,
            })
        }
    }

    /// Transmit one Ethernet frame (<= 1514 bytes). Returns true on success.
    pub fn send_frame(&mut self, data: &[u8]) -> bool {
        if data.len() > 1514 {
            return false;
        }
        unsafe {
            // virtio-net TX uses a 12-byte header (flags/gso) then the frame.
            let hdr = self.frame_buf as *mut u8;
            for i in 0..12 {
                core::ptr::write_volatile(hdr.add(i), 0);
            }
            let frame = self.frame_buf + 12;
            core::ptr::copy_nonoverlapping(data.as_ptr(), frame as *mut u8, data.len());

            // Descriptor chain: [0] hdr(12) -> [1] frame(len).
            let d = self.tx_desc as *mut Desc;
            core::ptr::write_volatile(d.add(0), Desc {
                addr: self.frame_buf, len: 12, flags: DESC_F_NEXT, next: 1,
            });
            core::ptr::write_volatile(d.add(1), Desc {
                addr: frame, len: data.len() as u32, flags: 0, next: 0,
            });

            let avail = self.tx_avail as *mut u16;
            let slot = (self.tx_idx % self.qnum) as usize;
            core::ptr::write_volatile(avail.add(2 + slot), 0); // head index 0
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            self.tx_idx = self.tx_idx.wrapping_add(1);
            core::ptr::write_volatile(avail.add(1), self.tx_idx);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);

            wr(self.base, QUEUE_NOTIFY, 1); // notify TX queue (index 1)

            let used = self.tx_used as *mut u16;
            let mut spins = 0u64;
            loop {
                let uid = core::ptr::read_volatile(used.add(1));
                if uid != self.tx_last {
                    self.tx_last = uid;
                    break;
                }
                spins += 1;
                if spins > 5_000_000 {
                    return false;
                }
                core::hint::spin_loop();
            }
            let isr = rd(self.base, INTERRUPT_STATUS);
            wr(self.base, INTERRUPT_ACK, isr);
            true
        }
    }

    /// Poll for one received Ethernet frame. Returns the frame length copied into
    /// `out` (header stripped), or None if nothing is pending.
    pub fn recv_frame(&mut self, out: &mut [u8]) -> Option<usize> {
        unsafe {
            let used = self.rx_used as *mut u16;
            let uid = core::ptr::read_volatile(used.add(1));
            if uid == self.rx_last {
                return None; // nothing new
            }
            // Used ring entry format: { id: u32, len: u32 } at used+4 + (idx%qnum)*8.
            let slot = (self.rx_last % (RX_BUFS as u16)) as usize;
            let base = (used as *const u8).add(4 + slot * 8);
            let id = core::ptr::read_volatile(base as *const u32) as usize;
            let total_len = core::ptr::read_volatile(base.add(4) as *const u32) as usize;
            self.rx_last = self.rx_last.wrapping_add(1);

            // Frame data follows the virtio-net header. Legacy virtio-net uses a
            // 10-byte header (flags:u8, gso_type:u8, hdr_len:u16, gso_size:u16,
            // csum_start:u16, csum_offset:u16). Modern uses 12.
            let hdr = if rd(self.base, VERSION) == 1 { 10usize } else { 12usize };
            let flen = total_len.saturating_sub(hdr).min(out.len());
            let src = (self.rx_bufs[id.min(RX_BUFS - 1)] + hdr as u64) as *const u8;
            core::ptr::copy_nonoverlapping(src, out.as_mut_ptr(), flen);

            // Re-post the buffer so the device can receive into it again.
            let ra = self.rx_avail as *mut u16;
            let aidx = core::ptr::read_volatile(ra.add(1));
            let aslot = (aidx % (RX_BUFS as u16)) as usize;
            core::ptr::write_volatile(ra.add(2 + aslot), id as u16);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            core::ptr::write_volatile(ra.add(1), aidx.wrapping_add(1));
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            wr(self.base, QUEUE_NOTIFY, 0);

            let isr = rd(self.base, INTERRUPT_STATUS);
            wr(self.base, INTERRUPT_ACK, isr);
            Some(flen)
        }
    }
}

static mut NET_LIVE: bool = false;
static mut NET: Option<NetDev> = None;

pub fn net_init_global() -> bool {
    unsafe {
        if NET_LIVE {
            return true;
        }
        match NetDev::init() {
            Some(n) => { NET = Some(n); NET_LIVE = true; true }
            None => false,
        }
    }
}

pub fn net_send(data: &[u8]) -> bool {
    unsafe {
        match NET.as_mut() {
            Some(n) => n.send_frame(data),
            None => false,
        }
    }
}

pub fn net_recv(out: &mut [u8]) -> Option<usize> {
    unsafe {
        match NET.as_mut() {
            Some(n) => n.recv_frame(out),
            None => None,
        }
    }
}
