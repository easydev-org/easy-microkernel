//! Platform description — NOT a driver.
//!
//! The only device fact the kernel knows: where the virtio-mmio transport window
//! lives and how many slots it has. It does not probe, program, or service any
//! device. A ring-3 driver asks for a `Device` capability covering a slot, maps
//! it (SYS_DEVICE_MAP) and programs the registers itself.

pub const MMIO_BASE: u64 = 0xfeb0_0000;
pub const MMIO_STRIDE: u64 = 0x200;
pub const MMIO_SLOTS: u64 = 32;

/// The MMIO window (base,len) for slot `i`, if in range.
pub fn slot_window(i: u64) -> Option<(u64, u64)> {
    if i >= MMIO_SLOTS {
        return None;
    }
    Some((MMIO_BASE + i * MMIO_STRIDE, MMIO_STRIDE))
}

/// Enumerate the bus to find which slot hosts device id `dev_id`. This is
/// platform enumeration (like reading a device tree / ACPI), NOT driving: it only
/// reads the read-only MAGIC and DEVICE_ID registers to identify a device, then
/// the kernel hands that slot to a ring-3 driver as a Device capability.
pub fn find_slot(dev_id: u32) -> Option<u64> {
    for i in 0..MMIO_SLOTS {
        let base = MMIO_BASE + i * MMIO_STRIDE;
        let magic = unsafe { core::ptr::read_volatile(base as *const u32) };
        if magic != 0x7472_6976 {
            continue;
        }
        let id = unsafe { core::ptr::read_volatile((base + 0x008) as *const u32) };
        if id == dev_id {
            return Some(i);
        }
    }
    None
}
