//! Capability table — the kernel's core authority primitive.
//!
//! A capability is an unforgeable handle to an object plus a rights mask.
//! Slot indices are per-thread and resolve through this table; they are the
//! ONLY way to name an object (no global PID/name namespace).

pub const MAX_SLOTS: usize = 64;

/// Rights that can be carried by a capability (seL4-style bitmask).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rights(pub u8);
impl Rights {
    pub const NONE: Rights = Rights(0);
    pub const READ: Rights = Rights(1 << 0);
    pub const WRITE: Rights = Rights(1 << 1);
    pub const GRANT: Rights = Rights(1 << 2);
    pub const SEND: Rights = Rights(1 << 3);
    pub const RECV: Rights = Rights(1 << 4);
    pub const ALL: Rights = Rights(0b1_1111);
    pub const RO: Rights = Rights(Self::READ.0 | Self::RECV.0);

    #[inline]
    pub const fn contains(self, other: Rights) -> bool {
        (self.0 & other.0) == other.0
    }
    #[inline]
    pub const fn and(self, other: Rights) -> Rights {
        Rights(self.0 & other.0)
    }
}

impl core::ops::BitOr for Rights {
    type Output = Rights;
    #[inline]
    fn bitor(self, other: Rights) -> Rights {
        Rights(self.0 | other.0)
    }
}

/// What an object a capability points at. In M1 these are just tags; later a cap
/// will point at a real kernel object (endpoint, frame, page table, ...).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    Empty,
    Endpoint(u64),
    Frame(u64),
    ClockPage,
    SharedPage(u64),
}

#[derive(Clone, Copy)]
pub struct Cap {
    pub kind: ObjKind,
    pub rights: Rights,
    pub badge: u64, // provenance: whom this cap was minted from
}

pub const EMPTY_CAP: Cap = Cap { kind: ObjKind::Empty, rights: Rights::NONE, badge: 0 };

impl ObjKind {
    /// Does this object reference the given object id?
    pub fn references(self, id: u64) -> bool {
        match self {
            ObjKind::Endpoint(x) => x == id,
            ObjKind::SharedPage(x) => x == id,
            ObjKind::Frame(_) | ObjKind::ClockPage | ObjKind::Empty => false,
        }
    }
}

pub struct CapTable {
    pub slots: [Cap; MAX_SLOTS],
}

impl CapTable {
    pub const fn new() -> Self {
        CapTable { slots: [EMPTY_CAP; MAX_SLOTS] }
    }

    /// Insert a freshly minted capability; returns its slot index or None if full.
    pub fn mint(&mut self, kind: ObjKind, rights: Rights, badge: u64) -> Option<usize> {
        for i in 0..MAX_SLOTS {
            if let ObjKind::Empty = self.slots[i].kind {
                self.slots[i] = Cap { kind, rights, badge };
                return Some(i);
            }
        }
        None
    }

    /// Derive a weaker capability from `src`. Fails if `src` lacks GRANT or
    /// the requested rights exceed the source rights (no amplification).
    pub fn derive(&mut self, src: usize, rights: Rights) -> Option<usize> {
        let c = self.slots.get(src).copied()?;
        if c.rights.contains(Rights::GRANT) && c.rights.contains(rights) {
            self.mint(c.kind, rights, c.badge)
        } else {
            None
        }
    }

    /// Revoke: invalidate the cap in `slot`. Later a real implementation walks the
    /// mint/derive tree (seL4 cteRevoke) and recursively deletes descendants.
    pub fn revoke(&mut self, slot: usize) -> bool {
        match self.slots.get_mut(slot) {
            Some(c) if c.kind != ObjKind::Empty => {
                *c = EMPTY_CAP;
                true
            }
            _ => false,
        }
    }

    #[inline]
    pub fn get(&self, slot: usize) -> Option<Cap> {
        let c = *self.slots.get(slot)?;
        if c.kind == ObjKind::Empty {
            None
        } else {
            Some(c)
        }
    }

    /// Revoke every capability in this table that references object `id`.
    /// Returns how many were revoked. This is the per-table half of object
    /// destruction (`object::destroy` calls it across all tasks).
    pub fn revoke_object(&mut self, id: u64) -> usize {
        let mut n = 0;
        for i in 0..MAX_SLOTS {
            if self.slots[i].kind.references(id) {
                self.slots[i] = EMPTY_CAP;
                n += 1;
            }
        }
        n
    }
}
