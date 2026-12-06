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

pub const MAX_GRANTS: usize = 16;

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
    // Two-phase atomic commit: plan everything first, reject if infeasible,
    // then apply. If planning fails, nothing is modified.
    match plan_actions(plan) {
        Ok(actions) => commit(&actions),
        Err(_) => Diff { minted: 0, revoked: 0, unchanged: 0 },
    }
}

/// Errors that make a plan infeasible (in which case nothing is applied).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TopoError {
    /// A task would need to mint a cap but has no free slot after revoking.
    TableFull,
    /// A grant names a task id out of range.
    BadTask,
    /// Too many actions to stage.
    TooManyActions,
}

/// One planned mutation for a single (task, object) pair.
#[derive(Clone, Copy)]
struct Action {
    tid: usize,
    obj: ObjKind,
    /// If Some, revoke existing rooted caps for obj then mint with these rights.
    /// If None, just revoke existing rooted caps for obj.
    mint: Option<Rights>,
}

pub const MAX_ACTIONS: usize = 64;

struct ActionSet {
    actions: [Option<Action>; MAX_ACTIONS],
    len: usize,
    unchanged: usize,
}

impl ActionSet {
    fn push(&mut self, a: Action) -> Result<(), TopoError> {
        if self.len >= MAX_ACTIONS {
            return Err(TopoError::TooManyActions);
        }
        self.actions[self.len] = Some(a);
        self.len += 1;
        Ok(())
    }
}

/// Count free capability slots in `tid`'s table.
fn free_slots(tid: usize) -> usize {
    let t = unsafe { &sched::TASKS[tid] };
    let mut n = 0;
    for slot in 0..crate::cap::MAX_SLOTS {
        if t.caps.get(slot).is_none() {
            n += 1;
        }
    }
    n
}

/// Phase 1 (read-only): compute the actions needed to reconcile the plan, and
/// verify each is feasible (task valid, enough capacity to mint). No mutation.
fn plan_actions(plan: &Plan) -> Result<ActionSet, TopoError> {
    let mut set = ActionSet { actions: [None; MAX_ACTIONS], len: 0, unchanged: 0 };

    'objects: for i in 0..plan.len {
        let g = match plan.grants[i] {
            Some(g) => g,
            None => continue,
        };
        if g.tid >= sched::MAX_TASKS {
            return Err(TopoError::BadTask);
        }
        // Dedup objects.
        for j in 0..i {
            if let Some(p) = plan.grants[j] {
                if same_object(p.kind, g.kind) {
                    continue 'objects;
                }
            }
        }
        let obj = g.kind;

        for tid in 0..sched::MAX_TASKS {
            match desired_rights(plan, tid, obj) {
                Some(rights) => {
                    if rights == Rights::NONE {
                        // Explicit "no authority" — revoke any rooted caps for obj.
                        if rooted_count(tid, obj) > 0 {
                            set.push(Action { tid, obj, mint: None })?;
                        }
                        continue;
                    }
                    if holds_exact(tid, obj, rights) {
                        set.unchanged += 1;
                        continue; // unchanged, no action
                    }
                    // Feasibility: we revoke all rooted caps for obj first, so the
                    // number we can free must cover the one mint. Since we revoke
                    // at least the stale caps for this object (>=0), the net slot
                    // requirement is: existing free slots + (rooted caps for obj)
                    // >= 1.
                    let rooted = rooted_count(tid, obj);
                    let have = free_slots(tid) + rooted;
                    if have < 1 {
                        return Err(TopoError::TableFull);
                    }
                    set.push(Action { tid, obj, mint: Some(rights) })?;
                }
                None => {
                    if rooted_count(tid, obj) > 0 {
                        set.push(Action { tid, obj, mint: None })?;
                    }
                }
            }
        }
    }
    Ok(set)
}

fn rooted_count(tid: usize, obj: ObjKind) -> usize {
    let t = unsafe { &sched::TASKS[tid] };
    let mut n = 0;
    for slot in 0..crate::cap::MAX_SLOTS {
        if let Some(c) = t.caps.get(slot) {
            if same_object(c.kind, obj) && c.parent < 0 {
                n += 1;
            }
        }
    }
    n
}

/// Phase 2: execute a validated action set. Never fails (capacity pre-checked).
fn commit(set: &ActionSet) -> Diff {
    let mut diff = Diff { minted: 0, revoked: 0, unchanged: set.unchanged };
    for i in 0..set.len {
        let a = match set.actions[i] {
            Some(a) => a,
            None => continue,
        };
        diff.revoked += revoke_all_for(a.tid, a.obj);
        if let Some(rights) = a.mint {
            let t = unsafe { &mut sched::TASKS[a.tid] };
            if t.caps.mint(a.obj, rights, 0).is_some() {
                diff.minted += 1;
            }
        }
    }
    diff
}

/// Two-phase apply that reports feasibility: on `Err`, absolutely nothing was
/// modified (planning is read-only). On `Ok`, the full plan was applied.
pub fn apply_atomic(plan: &Plan) -> Result<Diff, TopoError> {
    let actions = plan_actions(plan)?;
    let diff = commit(&actions);
    Ok(diff)
}

// ---- Generations + rollback (M16): NixOS-style topology history. ----

pub const MAX_GENERATIONS: usize = 8;

#[derive(Clone, Copy)]
struct Generation {
    plan: Plan,
    live: bool,
}

static mut GENS: [Generation; MAX_GENERATIONS] = [Generation { plan: Plan::empty(), live: false }; MAX_GENERATIONS];
/// Index of the current generation in GENS, or usize::MAX if none.
static mut CURRENT_GEN: usize = usize::MAX;
/// Next slot to write (ring buffer).
static mut NEXT_GEN: usize = 0;

/// Apply a plan and record it as a new generation (only on success).
/// Returns the diff and the new generation number (1-based count of slot+1).
pub fn switch(plan: &Plan) -> Result<(Diff, usize), TopoError> {
    let diff = apply_atomic(plan)?;
    unsafe {
        let slot = NEXT_GEN % MAX_GENERATIONS;
        GENS[slot] = Generation { plan: *plan, live: true };
        CURRENT_GEN = slot;
        NEXT_GEN += 1;
        Ok((diff, NEXT_GEN))
    }
}

/// Roll back to the previous generation by re-applying its plan. Returns the
/// diff of the rollback switch, or an error if there is no earlier generation
/// or it can no longer be applied.
pub fn rollback() -> Result<Diff, RollbackError> {
    unsafe {
        if CURRENT_GEN == usize::MAX {
            return Err(RollbackError::NoGeneration);
        }
        // Find the most recent live generation that isn't the current one.
        let mut prev: Option<usize> = None;
        // Walk back through the ring from the current slot.
        let cur = CURRENT_GEN;
        // Deterministically: the previous slot written before `cur`. We track a
        // monotonically increasing NEXT_GEN, so the previous generation is the
        // one written immediately before the current.
        if NEXT_GEN >= 2 {
            let prev_seq = NEXT_GEN - 2; // sequence number of previous generation
            let slot = prev_seq % MAX_GENERATIONS;
            if GENS[slot].live {
                prev = Some(slot);
            }
        }
        let slot = match prev {
            Some(s) => s,
            None => return Err(RollbackError::NoPrevious),
        };
        let plan = GENS[slot].plan;
        match apply_atomic(&plan) {
            Ok(diff) => {
                CURRENT_GEN = slot;
                NEXT_GEN -= 1;
                // Invalidate the generation we rolled back FROM so it can't be
                // silently reused as "previous" next time.
                let from_slot = cur;
                if from_slot != slot {
                    GENS[from_slot].live = false;
                }
                GENS[slot].live = true;
                Ok(diff)
            }
            Err(_) => Err(RollbackError::Infeasible),
        }
    }
}

/// Number of generations recorded so far.
pub fn generation_count() -> usize {
    unsafe { NEXT_GEN }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RollbackError {
    NoGeneration,
    NoPrevious,
    Infeasible,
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
