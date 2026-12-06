//! Declarative capability topology + atomic switch (M10).
//!
//! This is the payoff of the whole design: instead of imperatively minting and
//! revoking capabilities, a caller declares the *desired* capability topology —
//! a set of `Grant { task, kind, rights }` entries — and `apply()` reconciles the
//! live capability tables against it:
//!
//!   * grants already satisfied are left untouched (server keeps running, no
//!     restart — "only change what changed"),
//!   * missing grants are minted,
//!   * rooted capabilities for an object that the plan scopes but no longer
//!     lists for a task are revoked.
//!
//! The shared clock page (ClockPage), kernel-caps in slot 0/1 registry objects
//! and any object NOT mentioned in the plan are never touched — reconciliation
//! is scoped strictly to the objects the plan names.

use crate::cap::{ObjKind, Rights};
use crate::sched;

pub const MAX_GRANTS: usize = 32;

/// One desired grant: give `tid` a capability for `kind` with `rights`.
#[derive(Clone, Copy)]
pub struct Grant {
    pub tid: usize,
    pub kind: ObjKind,
    pub rights: Rights,
}

impl Grant {
    pub const fn new(tid: usize, kind: ObjKind, rights: Rights) -> Self {
        Grant { tid, kind, rights }
    }
}

#[derive(Clone, Copy)]
pub struct Plan {
    pub grants: [Option<Grant>; MAX_GRANTS],
    pub len: usize,
}

impl Plan {
    pub const fn empty() -> Self {
        Plan { grants: [None; MAX_GRANTS], len: 0 }
    }
    pub fn push(&mut self, g: Grant) -> bool {
        if self.len >= MAX_GRANTS {
            return false;
        }
        self.grants[self.len] = Some(g);
        self.len += 1;
        true
    }
}

/// Summary of what a reconciliation did.
#[derive(Clone, Copy)]
pub struct Diff {
    pub minted: usize,
    pub revoked: usize,
    pub unchanged: usize,
}

#[inline]
fn same_object(a: ObjKind, b: ObjKind) -> bool {
    match (a, b) {
        (ObjKind::Endpoint(x), ObjKind::Endpoint(y)) => x == y,
        (ObjKind::SharedPage(x), ObjKind::SharedPage(y)) => x == y,
        _ => false,
    }
}

/// Desired rights for `(tid, object)` in the plan, if any.
fn desired_rights(plan: &Plan, tid: usize, obj: ObjKind) -> Option<Rights> {
    for i in 0..plan.len {
        if let Some(g) = plan.grants[i] {
            if g.tid == tid && same_object(g.kind, obj) {
                return Some(g.rights);
            }
        }
    }
    None
}

/// Does `tid` hold a rooted cap for `obj` whose rights == `rights` exactly?
fn holds_exact(tid: usize, obj: ObjKind, rights: Rights) -> bool {
    let t = unsafe { &sched::TASKS[tid] };
    for slot in 0..crate::cap::MAX_SLOTS {
        if let Some(c) = t.caps.get(slot) {
            if c.parent < 0 && same_object(c.kind, obj) && c.rights == rights {
                return true;
            }
        }
    }
    false
}

/// Revoke every rooted cap in `tid` for `obj` (recursively, by derivation tree).
fn revoke_all_for(tid: usize, obj: ObjKind) -> usize {
    let t = unsafe { &mut sched::TASKS[tid] };
    let mut n = 0;
    for slot in 0..crate::cap::MAX_SLOTS {
        if let Some(c) = t.caps.get(slot) {
            if same_object(c.kind, obj) && c.parent < 0 {
                n += t.caps.revoke(slot);
            }
        }
    }
    n
}

/// Reconcile the live capability tables against the desired `plan`.
///
/// For every distinct object named in the plan, and every task, we compute the
/// desired rights for that (task, object) pair and drive the table to exactly
/// that: drop any rooted caps for the object that don't match, then mint the
/// desired cap if it isn't already present. Objects not mentioned in the plan
/// are never touched.
pub fn apply(plan: &Plan) -> Diff {
    let mut diff = Diff { minted: 0, revoked: 0, unchanged: 0 };

    // Iterate over distinct objects named by the plan.
    'objects: for i in 0..plan.len {
        let g = match plan.grants[i] {
            Some(g) => g,
            None => continue,
        };
        // Skip if we've already handled this object (dedup).
        for j in 0..i {
            if let Some(p) = plan.grants[j] {
                if same_object(p.kind, g.kind) {
                    continue 'objects;
                }
            }
        }
        let obj = g.kind;

        for tid in 0..sched::MAX_TASKS {
            let want = desired_rights(plan, tid, obj);
            match want {
                Some(rights) => {
                    if holds_exact(tid, obj, rights) {
                        diff.unchanged += 1;
                    } else {
                        // Replace any stale/over-broad caps for this object first.
                        diff.revoked += revoke_all_for(tid, obj);
                        let t = unsafe { &mut sched::TASKS[tid] };
                        if t.caps.mint(obj, rights, 0).is_some() {
                            diff.minted += 1;
                        }
                    }
                }
                None => {
                    // Not desired for this task: revoke any rooted caps it holds
                    // for the object (this is the "drop removed grant" half).
                    let n = revoke_all_for(tid, obj);
                    if n > 0 {
                        diff.revoked += n;
                    }
                }
            }
        }
    }

    diff
}

impl Diff {
    pub fn describe(&self) {
        crate::serial::write_str("[mk]   topology diff: minted=");
        crate::serial::write_u32(self.minted as u32);
        crate::serial::write_str(" revoked=");
        crate::serial::write_u32(self.revoked as u32);
        crate::serial::write_str(" unchanged=");
        crate::serial::write_u32(self.unchanged as u32);
        crate::serial::write_str("\n");
    }
}
