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

/// Find the virtio-mmio slot hosting a block device. Returns the MMIO base.
pub fn find_block() -> Option<u64> {
    for i in 0..MMIO_SLOTS {
        let base = MMIO_BASE + i * MMIO_STRIDE;
        if rd(base, MAGIC) != VIRTIO_MAGIC {
            continue;
        }
        let dev = rd(base, DEVICE_ID);
        serial::write_str("[mk]   virtio-mmio slot ");
        serial::write_u32(i as u32);
        serial::write_str(" base=");
        serial::write_hex(base);
        serial::write_str(" ver=");
        serial::write_u32(rd(base, VERSION));
        serial::write_str(" dev=");
        serial::write_u32(dev);
        serial::write_str("\n");
        if dev == DEV_BLOCK {
            return Some(base);
        }
    }
    None
}

/// Probe and print all virtio-mmio slots (diagnostic).
pub fn probe_all() {
    for i in 0..MMIO_SLOTS {
        let base = MMIO_BASE + i * MMIO_STRIDE;
        if rd(base, MAGIC) == VIRTIO_MAGIC {
            serial::write_str("[mk]   virtio slot ");
            serial::write_u32(i as u32);
            serial::write_str(" dev=");
            serial::write_u32(rd(base, DEVICE_ID));
            serial::write_str("\n");
        }
    }
}

// ---- virtqueue structures (legacy layout, guest-physical addresses) ----

#[repr(C)]
#[derive(Clone, Copy)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

pub struct VirtioBlk {
    base: u64,
    qnum: u16,
    desc: u64,
    avail: u64,
    used: u64,
    last_used: u16,
    // One scratch request buffer per call (contiguous frames).
    req_phys: u64,
    capacity_sectors: u64,
}

impl VirtioBlk {
    pub fn init() -> Option<Self> {
        let base = find_block()?;
        unsafe {
            // Reset.
            wr(base, STATUS, 0);
            wr(base, STATUS, S_ACK);
            wr(base, STATUS, S_ACK | S_DRIVER);
            // Legacy: read device features, accept none of the optional bits.
            let _feat = rd(base, DEVICE_FEATURES);
            wr(base, DRIVER_FEATURES, 0);

            // Queue 0 (legacy): guest page size + align, then QUEUE_PFN.
            wr(base, GUEST_PAGE_SIZE, 4096);
            wr(base, QUEUE_SEL, 0);
            let qmax = rd(base, QUEUE_NUM_MAX);
            let qnum = core::cmp::min(qmax, 8) as u16;
            if qnum == 0 {
                return None;
            }
            wr(base, QUEUE_NUM, qnum as u32);
            wr(base, QUEUE_ALIGN, 4096);

            // The whole virtqueue (desc + avail + used) is one contiguous,
            // page-aligned region; QUEUE_PFN = region_phys / guest_page_size.
            let desc_bytes = qnum as usize * 16;
            let avail_off = desc_bytes;
            let avail_bytes = 4 + 2 * qnum as usize;
            let used_off = (avail_off + avail_bytes + 4095) & !4095;
            let used_bytes = 4 + 8 * qnum as usize;
            let total = used_off + used_bytes;
            let qframes = (total + pmm::FRAME_SIZE - 1) / pmm::FRAME_SIZE;
            let qphys = pmm::alloc_contiguous(qframes)?;
            core::ptr::write_bytes(qphys as *mut u8, 0, qframes * pmm::FRAME_SIZE);
            let desc = qphys;
            let avail = qphys + avail_off as u64;
            let used = qphys + used_off as u64;
            wr(base, QUEUE_PFN, (qphys / 4096) as u32);

            wr(base, STATUS, S_ACK | S_DRIVER | S_DRIVER_OK);

            // Request buffer: 16-byte header + 512-byte data + 1 status, in one
            // contiguous frame (identity-mapped, so phys == virtual).
            let req_phys = pmm::alloc_contiguous(1)?;

            // Capacity is in 512-byte sectors, at config offset 0x100 (u64).
            let lo = rd(base, 0x100) as u64;
            let hi = rd(base, 0x104) as u64;
            let capacity_sectors = lo | (hi << 32);

            // Silence unused warning.
            Some(VirtioBlk {
                base,
                qnum,
                desc,
                avail,
                used,
                last_used: 0,
                req_phys,
                capacity_sectors,
            })
        }
    }

    pub fn capacity_sectors(&self) -> u64 {
        self.capacity_sectors
    }

    /// Read one 512-byte sector into `out` (must be 512 bytes).
    pub fn read_sector(&mut self, sector: u64, out: &mut [u8; 512]) -> bool {
        self.do_io(0, sector, out, false)
    }

    /// Write one 512-byte sector from `data`.
    pub fn write_sector(&mut self, sector: u64, data: &[u8; 512]) -> bool {
        let mut buf = *data;
        self.do_io(1, sector, &mut buf, true)
    }

    /// Generic request: type 0 = in (device->mem), 1 = out (mem->device).
    /// For reads, `buf` receives data; for writes, `buf` is the source.
    fn do_io(&mut self, rtype: u32, sector: u64, buf: &mut [u8; 512], write: bool) -> bool {
        unsafe {
            let req = self.req_phys as *mut u8;
            core::ptr::write_volatile(req as *mut u32, rtype);
            core::ptr::write_volatile((req as *mut u32).add(1), 0);
            core::ptr::write_volatile((req as *mut u64).add(1), sector);
            let data_phys = self.req_phys + 16;
            let status_phys = self.req_phys + 16 + 512;
            // For writes, copy the source data into the device-visible buffer.
            if write {
                core::ptr::copy_nonoverlapping(buf.as_ptr(), data_phys as *mut u8, 512);
            }
            core::ptr::write_volatile(status_phys as *mut u8, 0xff);

            // Descriptor 0: header (read-only, next=1).
            let d = self.desc as *mut Desc;
            core::ptr::write_volatile(d.add(0), Desc {
                addr: self.req_phys, len: 16, flags: DESC_F_NEXT, next: 1,
            });
            // Descriptor 1: data. Read: device writes (DESC_F_WRITE). Write: guest
            // provides data (no DESC_F_WRITE).
            let data_flags = if write {
                DESC_F_NEXT
            } else {
                DESC_F_NEXT | DESC_F_WRITE
            };
            core::ptr::write_volatile(d.add(1), Desc {
                addr: data_phys, len: 512, flags: data_flags, next: 2,
            });
            // Descriptor 2: status (device writes).
            core::ptr::write_volatile(d.add(2), Desc {
                addr: status_phys, len: 1, flags: DESC_F_WRITE, next: 0,
            });

            // Add head=0 to the avail ring.
            let avail = self.avail as *mut u16;
            let idx = core::ptr::read_volatile(avail.add(1));
            let slot = (idx % self.qnum) as usize;
            core::ptr::write_volatile(avail.add(2 + slot), 0);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst); // ensure descriptor writes visible before idx bump
            core::ptr::write_volatile(avail.add(1), idx.wrapping_add(1));
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);

            // Notify.
            wr(self.base, QUEUE_NOTIFY, 0);

            // Wait for the used ring to advance (polled, bounded).
            let used = self.used as *mut u16;
            let mut spins: u64 = 0;
            loop {
                let uid = core::ptr::read_volatile(used.add(1));
                if uid != self.last_used {
                    self.last_used = uid;
                    break;
                }
                spins += 1;
                if spins > 5_000_000 {
                    crate::serial::write_str("[mk]   blk: TIMEOUT waiting used.id, status_reg=");
                    crate::serial::write_hex(rd(self.base, INTERRUPT_STATUS) as u64);
                    crate::serial::write_str("\n");
                    return false;
                }
                core::hint::spin_loop();
            }
            // ACK interrupt.
            let isr = rd(self.base, INTERRUPT_STATUS);
            wr(self.base, INTERRUPT_ACK, isr);

            // Check status byte: 0 = OK.
            let st = core::ptr::read_volatile(status_phys as *const u8);
            if st != 0 {
                return false;
            }
            // Copy data out on reads.
            if !write {
                core::ptr::copy_nonoverlapping(data_phys as *const u8, buf.as_mut_ptr(), 512);
            }
            true
        }
    }
}

// ---- Global device handle used by the block-capability syscall ----

static mut DEV_LIVE: bool = false;
static mut DEV: Option<VirtioBlk> = None;

/// Initialise the block device once and remember it.
pub fn init_global() -> bool {
    unsafe {
        if DEV_LIVE {
            return true;
        }
        match VirtioBlk::init() {
            Some(b) => {
                DEV = Some(b);
                DEV_LIVE = true;
                true
            }
            None => false,
        }
    }
}

pub fn capacity() -> u64 {
    unsafe { DEV.as_ref().map(|d| d.capacity_sectors()).unwrap_or(0) }
}

/// Read `sector` into physical frame `frame` (identity mapped). Called by the
/// kernel on behalf of a task holding a Block capability. Returns true on success.
pub fn read_sector_into(frame: u64, sector: u64) -> bool {
    unsafe {
        match DEV.as_mut() {
            Some(d) => {
                let mut tmp = [0u8; 512];
                if !d.read_sector(sector, &mut tmp) {
                    return false;
                }
                core::ptr::copy_nonoverlapping(tmp.as_ptr(), frame as *mut u8, 512);
                true
            }
            None => false,
        }
    }
}

/// Write the contents of physical frame `frame` to `sector`. Called by the kernel
/// on behalf of a task holding a WRITE Block capability.
pub fn write_sector_from(frame: u64, sector: u64) -> bool {
    unsafe {
        match DEV.as_mut() {
            Some(d) => {
                let mut tmp = [0u8; 512];
                core::ptr::copy_nonoverlapping(frame as *const u8, tmp.as_mut_ptr(), 512);
                d.write_sector(sector, &tmp)
            }
            None => false,
        }
    }
}

/// Kernel-side raw sector read (for independent verification).
pub fn kernel_read_sector(sector: u64, out: &mut [u8; 512]) -> bool {
    unsafe {
        match DEV.as_mut() {
            Some(d) => d.read_sector(sector, out),
            None => false,
        }
    }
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
