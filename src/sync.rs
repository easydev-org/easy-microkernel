//! SMP primitives: a spinlock that also disables local interrupts on acquire.
//!
//! Kernel critical sections (scheduler/run-queue, IPC rendezvous, object table)
//! take these so a second CPU (or an IRQ on the same CPU) cannot observe a torn
//! state. Locks are never held across a context switch or a blocking IPC.

use core::sync::atomic::{AtomicBool, Ordering};

pub struct SpinLock {
    locked: AtomicBool,
}

pub struct Guard {
    lock: &'static SpinLock,
    if_was: bool,
}

impl SpinLock {
    pub const fn new() -> Self {
        SpinLock { locked: AtomicBool::new(false) }
    }

    pub fn lock(&'static self) -> Guard {
        // Save IF and disable local interrupts, then acquire the lock.
        let if_was = crate::cpu::interrupts_enabled();
        crate::cpu::disable_interrupts();
        while self.locked.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            core::hint::spin_loop();
        }
        Guard { lock: self, if_was }
    }

    fn unlock(&self) {
        self.locked.store(false, Ordering::Release);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.lock.unlock();
        if self.if_was {
            crate::cpu::enable_interrupts();
        }
    }
}

/// The Big Kernel Lock (BKL): a single global lock serializing cross-core access
/// to shared, non-per-CPU kernel state (the object table, capability tables that
/// span tasks). Coarse by design (seL4-style): correctness first; hot per-CPU
/// paths and the PMM's own spinlock don't take it.
pub static BKL: SpinLock = SpinLock::new();

/// The scheduler lock: serializes access to the shared task table (`TASKS`) and
/// per-core scheduling state during pick/update. Held only for the short
/// critical section in `schedule()` / state transitions — NEVER across a
/// context switch or an IPC block, so it cannot deadlock.
pub static SCHED: SpinLock = SpinLock::new();
