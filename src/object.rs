//! First-class kernel objects and their lifecycle.
//!
//! Endpoints and shared pages are real kernel objects with an identity and a
//! lifetime: `create` mints an object id, `destroy` invalidates it and revokes
//! every capability that references it.
//!
//! Shared pages (M12) additionally own one physical frame. Any task holding a
//! capability to the page can have that *same physical frame* mapped into its
//! address space — a zero-copy data plane between tasks. No data is ever copied
//! through IPC; only the capability (the authorization) is passed.

use crate::cap::{CapTable, ObjKind, Rights};
use crate::pmm;

pub const MAX_OBJ: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObjType {
    Endpoint,
    SharedPage,
    Block,
    Net,
    /// A device-MMIO window (physical base+len) that can be mapped into the
    /// holder's address space so a ring-3 driver can program the device itself.
    Device,
    /// A contiguous multi-page shared region (DMA rings, large buffers).
    SharedRegion,
}

#[derive(Clone, Copy)]
struct Entry {
    live: bool,
    ty: ObjType,
    /// Physical frame backing a SharedPage (0 for endpoints).
    frame: u64,
    /// Device MMIO base + length (for Device objects).
    mmio_base: u64,
    mmio_len: u64,
}

const DEAD: Entry = Entry { live: false, ty: ObjType::Endpoint, frame: 0, mmio_base: 0, mmio_len: 0 };

static mut OBJS: [Entry; MAX_OBJ] = [DEAD; MAX_OBJ];

/// Object ids live in a high range so they never collide with the small
/// endpoint indices (1, 3, 10, 11) used directly as `ObjKind::Endpoint(n)`.
const OBJ_ID_BASE: u64 = 0x1000_0000;

/// Create a new object of `ty`; returns its object id (used in `ObjKind`).
/// A SharedPage allocates and owns one physical frame here.
pub fn create(ty: ObjType) -> Option<u64> {
    create_full(ty, 0, 0)
}

/// Create a contiguous shared region of `pages` frames; returns its id.
pub fn create_region(pages: usize) -> Option<u64> {
    if pages == 0 || pages > 256 {
        return None;
    }
    let base = pmm::alloc_contiguous(pages)?;
    if base == 0 {
        return None;
    }
    unsafe { core::ptr::write_bytes(base as *mut u8, 0, pages * pmm::FRAME_SIZE) };
    unsafe {
        for i in 0..MAX_OBJ {
            if !OBJS[i].live {
                OBJS[i] = Entry {
                    live: true,
                    ty: ObjType::SharedRegion,
                    frame: base,
                    mmio_base: 0,
                    mmio_len: (pages * pmm::FRAME_SIZE) as u64,
                };
                return Some(OBJ_ID_BASE + (i as u64) + 1);
            }
        }
    }
    None
}

/// (physical base, total bytes) of a live SharedRegion.
pub fn region_info(id: u64) -> Option<(u64, u64)> {
    match idx(id) {
        Some(i) => unsafe {
            if OBJS[i].live && OBJS[i].ty == ObjType::SharedRegion {
                Some((OBJS[i].frame, OBJS[i].mmio_len))
            } else {
                None
            }
        },
        None => None,
    }
}

/// Is `frame` inside any live shared region (for free_user_space)?
pub fn is_region_frame(frame: u64) -> bool {
    let f = frame & !0xfff;
    unsafe {
        for i in 0..MAX_OBJ {
            if OBJS[i].live && OBJS[i].ty == ObjType::SharedRegion && OBJS[i].frame != 0 {
                let b = OBJS[i].frame & !0xfff;
                if f >= b && f < b + OBJS[i].mmio_len {
                    return true;
                }
            }
        }
    }
    false
}

/// Create an object; for Device, pass the MMIO phys base+len.
pub fn create_full(ty: ObjType, mmio_base: u64, mmio_len: u64) -> Option<u64> {
    let frame = if ty == ObjType::SharedPage {
        let f = pmm::alloc_frame()?;
        unsafe { core::ptr::write_bytes(f as *mut u8, 0, pmm::FRAME_SIZE) };
        f
    } else {
        0
    };
    unsafe {
        for i in 0..MAX_OBJ {
            if !OBJS[i].live {
                OBJS[i] = Entry { live: true, ty, frame, mmio_base, mmio_len };
                return Some(OBJ_ID_BASE + (i as u64) + 1);
            }
        }
    }
    None
}

/// Device MMIO base+len for a Device object.
pub fn device_mmio(id: u64) -> Option<(u64, u64)> {
    match idx(id) {
        Some(i) => unsafe {
            if OBJS[i].live && OBJS[i].ty == ObjType::Device {
                Some((OBJS[i].mmio_base, OBJS[i].mmio_len))
            } else {
                None
            }
        },
        None => None,
    }
}

fn idx(id: u64) -> Option<usize> {
    if id < OBJ_ID_BASE {
        return None;
    }
    let i = (id - OBJ_ID_BASE - 1) as usize;
    if i < MAX_OBJ {
        Some(i)
    } else {
        None
    }
}

pub fn is_live(id: u64) -> bool {
    match idx(id) {
        Some(i) => unsafe { OBJS[i].live },
        None => false,
    }
}

pub fn obj_type(id: u64) -> Option<ObjType> {
    match idx(id) {
        Some(i) => unsafe {
            if OBJS[i].live {
                Some(OBJS[i].ty)
            } else {
                None
            }
        },
        None => None,
    }
}

/// The physical frame backing a live SharedPage object, if any.
pub fn shared_frame(id: u64) -> Option<u64> {
    match idx(id) {
        Some(i) => unsafe {
            if OBJS[i].live && OBJS[i].ty == ObjType::SharedPage {
                Some(OBJS[i].frame)
            } else {
                None
            }
        },
        None => None,
    }
}

/// Destroy an object: mark it dead, free its frame (for shared pages), and
/// revoke every capability in every task that references it. Returns the number
/// of capabilities revoked.
pub fn destroy(id: u64) -> usize {
    let i = match idx(id) {
        Some(i) => i,
        None => return 0,
    };
    let (frame, is_region, region_len) = unsafe {
        if !OBJS[i].live {
            return 0;
        }
        OBJS[i].live = false;
        let f = OBJS[i].frame;
        let reg = OBJS[i].ty == ObjType::SharedRegion;
        let rl = OBJS[i].mmio_len;
        OBJS[i].frame = 0;
        (f, reg, rl)
    };
    let n = crate::sched::revoke_object_everywhere(id);
    if frame != 0 {
        if is_region {
            let pages = (region_len as usize + pmm::FRAME_SIZE - 1) / pmm::FRAME_SIZE;
            for p in 0..pages {
                let f = frame + (p * pmm::FRAME_SIZE) as u64;
                crate::sched::unmap_frame_everywhere(f);
                pmm::free_frame(f);
            }
        } else {
            crate::sched::unmap_frame_everywhere(frame);
            pmm::free_frame(frame);
        }
    }
    n
}

/// Is `frame` the backing frame of any live shared-page object?
pub fn is_live_object_frame(frame: u64) -> bool {
    let f = frame & !0xfff;
    unsafe {
        for i in 0..MAX_OBJ {
            if OBJS[i].live && OBJS[i].ty == ObjType::SharedPage && OBJS[i].frame != 0
                && (OBJS[i].frame & !0xfff) == f
            {
                return true;
            }
        }
    }
    false
}

/// Revoke matching capabilities from a specific table (e.g. the kernel's own).
pub fn revoke_in(table: &mut CapTable, id: u64) -> usize {
    table.revoke_object(id)
}

#[allow(dead_code)]
pub fn kinds() -> [ObjKind; 0] {
    let _ = Rights::NONE;
    []
}
