//! Capability table — the kernel's core authority primitive.
//!
//! A capability is an unforgeable handle to an object plus a rights mask.
//! Slot indices are per-thread and resolve through this table; they are the
//! ONLY way to name an object (no global PID/name namespace).

pub const MAX_SLOTS: usize = 256;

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
    Device(u64),
    SharedRegion(u64),
    Notification(u64),
    /// Untyped memory: a physical region retypeable into typed objects.
    Untyped(u64),
    /// A thread control block object (seL4 TCB).
    Tcb(u64),
    /// A scheduling-context object (seL4 SchedContext).
    SchedContext(u64),
    /// A virtual address space (seL4 VSpace) — a page-table root.
    VSpace(u64),
}

#[derive(Clone, Copy)]
pub struct Cap {
    pub kind: ObjKind,
    pub rights: Rights,
    pub badge: u64,     // provenance: whom this cap was minted from
    pub parent: i16,    // slot of the cap this was derived from; -1 = rooted cap
}

pub const EMPTY_CAP: Cap = Cap { kind: ObjKind::Empty, rights: Rights::NONE, badge: 0, parent: -1 };

impl ObjKind {
    /// Does this object reference the given object id?
    pub fn references(self, id: u64) -> bool {
        match self {
            ObjKind::Endpoint(x) => x == id,
            ObjKind::SharedPage(x) => x == id,
            ObjKind::Device(x) => x == id,
            ObjKind::SharedRegion(x) => x == id,
            ObjKind::Notification(x) => x == id,
            ObjKind::Untyped(x) => x == id,
            ObjKind::Tcb(x) => x == id,
            ObjKind::SchedContext(x) => x == id,
            ObjKind::VSpace(x) => x == id,
            ObjKind::Frame(_) | ObjKind::ClockPage | ObjKind::Empty => false,
        }
    }
}

pub struct CapTable {
    pub slots: [Cap; MAX_SLOTS],
    /// O(1) endpoint-rights index: for each endpoint rendezvous key (0..256), the
    /// OR of the rights held via (possibly several) Endpoint caps to that key. It is
    /// rebuilt whenever the table mutates, so the hot IPC authorization path
    /// (`check_ep_cap`) is an O(1) lookup rather than a linear slot scan — the seL4
    /// CNode-style fast path. Index is only valid after a `reindex`.
    pub ep_rights: [u8; 256],
}

/// Resolve a cap's endpoint identifier to its rendezvous key (small static ids are
/// used directly; high object ids map to their allocated EPS slot). Mirrors
/// `sched::resolve_ep`; kept here so the index can be built without the scheduler.
fn ep_key_of(x: u64) -> Option<usize> {
    let k = if x < 256 { x } else { crate::object::endpoint_slot(x)? as u64 };
    Some(k as usize)
}

impl CapTable {
    pub const fn new() -> Self {
        CapTable { slots: [EMPTY_CAP; MAX_SLOTS], ep_rights: [0; 256] }
    }

    /// Rebuild the O(1) endpoint-rights index from the slot array. Called after any
    /// mutation (mint/derive/revoke/revoke_object).
    fn reindex(&mut self) {
        self.ep_rights = [0u8; 256];
        for s in 0..MAX_SLOTS {
            if let ObjKind::Endpoint(x) = self.slots[s].kind {
                if let Some(k) = ep_key_of(x) {
                    self.ep_rights[k] |= self.slots[s].rights.0;
                }
            }
        }
    }

    /// O(1) check: does this table hold an Endpoint cap on rendezvous key `key` with
    /// rights `need`? Uses the incrementally-maintained index.
    #[inline]
    pub fn ep_rights_has(&self, key: usize, need: Rights) -> bool {
        key < 256 && (self.ep_rights[key] & need.0) == need.0
    }

    /// Insert a freshly minted capability; returns its slot index or None if full.
    pub fn mint(&mut self, kind: ObjKind, rights: Rights, badge: u64) -> Option<usize> {
        self.mint_child(kind, rights, badge, -1)
    }

    /// Mint a capability that records `parent` as the slot it was derived from.
    pub fn mint_child(&mut self, kind: ObjKind, rights: Rights, badge: u64, parent: i16) -> Option<usize> {
        for i in 0..MAX_SLOTS {
            if let ObjKind::Empty = self.slots[i].kind {
                self.slots[i] = Cap { kind, rights, badge, parent };
                if let ObjKind::Endpoint(x) = kind {
                    if let Some(k) = ep_key_of(x) {
                        self.ep_rights[k] |= rights.0;
                    }
                }
                return Some(i);
            }
        }
        None
    }

    /// Derive a weaker capability from `src`. Fails if `src` lacks GRANT or
    /// the requested rights exceed the source rights (no amplification). The new
    /// cap records `src` as its parent so it can be revoked recursively.
    pub fn derive(&mut self, src: usize, rights: Rights) -> Option<usize> {
        let c = self.slots.get(src).copied()?;
        if c.kind != ObjKind::Empty && c.rights.contains(Rights::GRANT) && c.rights.contains(rights) {
            self.mint_child(c.kind, rights, c.badge, src as i16)
        } else {
            None
        }
    }

    /// Revoke a capability and, recursively, every capability derived from it
    /// (seL4 `cteRevoke` semantics). Returns the total number revoked.
    pub fn revoke(&mut self, slot: usize) -> usize {
        if slot >= MAX_SLOTS || self.slots[slot].kind == ObjKind::Empty {
            return 0;
        }
        let n = self.revoke_subtree(slot as i16);
        self.reindex();
        n
    }

    fn revoke_subtree(&mut self, root: i16) -> usize {
        // First, collect every slot in the derivation subtree of `root` (root
        // itself plus all transitive descendants), reading parent links while
        // everything is still live. This avoids clearing a mid-node and losing
        // the parent links needed to reach deeper descendants.
        let mut in_tree = [false; MAX_SLOTS];
        in_tree[root as usize] = true;
        // Fixed-point expansion: mark any live cap whose parent is in the tree.
        loop {
            let mut changed = false;
            for i in 0..MAX_SLOTS {
                if in_tree[i] {
                    continue;
                }
                if self.slots[i].kind == ObjKind::Empty {
                    continue;
                }
                let p = self.slots[i].parent;
                if p >= 0 && in_tree[p as usize] {
                    in_tree[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Now clear all members.
        let mut n = 0;
        for i in 0..MAX_SLOTS {
            if in_tree[i] {
                self.slots[i] = EMPTY_CAP;
                n += 1;
            }
        }
        n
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
        if n > 0 {
            self.reindex();
        }
        n
    }
}
