//! First-class kernel objects and their lifecycle (M8).
//!
//! Until now, endpoints and shared pages were implicit: a capability just carried
//! a kind tag and a number. M8 makes them *real objects* with an identity and a
//! lifetime: `create` mints an object id, `destroy` invalidates it and revokes
//! every capability that references it. This is the object-lifecycle half of the
//! "capability + revoke" design.

use crate::cap::{CapTable, ObjKind, Rights};

pub const MAX_OBJ: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObjType {
    Endpoint,
    SharedPage,
}

#[derive(Clone, Copy)]
struct Entry {
    live: bool,
    ty: ObjType,
}

const DEAD: Entry = Entry { live: false, ty: ObjType::Endpoint };

static mut OBJS: [Entry; MAX_OBJ] = [DEAD; MAX_OBJ];
static mut NEXT_ID: u64 = 1;

/// Object ids live in a high range so they never collide with the small
/// endpoint indices (1, 3, 10, 11) used directly as `ObjKind::Endpoint(n)`.
const OBJ_ID_BASE: u64 = 0x1000_0000;

/// Create a new object of `ty`; returns its object id (used in `ObjKind`).
pub fn create(ty: ObjType) -> Option<u64> {
    unsafe {
        for i in 0..MAX_OBJ {
            if !OBJS[i].live {
                OBJS[i] = Entry { live: true, ty };
                return Some(OBJ_ID_BASE + (i as u64) + 1);
            }
        }
        None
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

/// Destroy an object: mark it dead and revoke every capability in every task
/// that references it. Returns the number of capabilities revoked.
pub fn destroy(id: u64) -> usize {
    let i = match idx(id) {
        Some(i) => i,
        None => return 0,
    };
    unsafe {
        if !OBJS[i].live {
            return 0;
        }
        OBJS[i].live = false;
    }
    crate::sched::revoke_object_everywhere(id)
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
