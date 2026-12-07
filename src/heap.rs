//! Kernel heap: a bump allocator over frames obtained from the PMM.
//! M2 priority is "alloc works"; M3 can replace this with a real free-list/slab.

use crate::pmm;
use core::alloc::{GlobalAlloc, Layout};

const HEAP_CHUNK: usize = 64 * 1024; // grow by 64 KiB at a time

struct Bump {
    next: usize,
    end: usize,
}

static mut BUMP: Bump = Bump { next: 0, end: 0 };

/// Kernel heap spinlock. Disables local interrupts while held so a timer IRQ on
/// the SAME core can never re-enter the allocator (which would deadlock on a
/// non-recursive spinlock) — required now that APs can allocate concurrently.
struct HeapLock(core::sync::atomic::AtomicBool);
impl HeapLock {
    const fn new() -> Self {
        HeapLock(core::sync::atomic::AtomicBool::new(false))
    }
    fn lock(&self) -> bool {
        use core::sync::atomic::Ordering;
        let if_was = crate::cpu::interrupts_enabled();
        crate::cpu::disable_interrupts();
        while self
            .0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        if_was
    }
    fn unlock(&self, if_was: bool) {
        self.0.store(false, core::sync::atomic::Ordering::Release);
        if if_was {
            crate::cpu::enable_interrupts();
        }
    }
}
static HEAP_LOCK: HeapLock = HeapLock::new();

pub struct BumpAlloc;

unsafe impl GlobalAlloc for BumpAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _if_was = HEAP_LOCK.lock();
        let align = layout.align().max(16);
        let size = layout.size().max(1);

        let mut next = BUMP.next;
        let mut end = BUMP.end;
        let aligned = (next + align - 1) & !(align - 1);

        if aligned + size > end {
            // grow: allocate one contiguous run covering this alloc + a floor
            let want = core::cmp::max(size + align, HEAP_CHUNK);
            let frames = (want + pmm::FRAME_SIZE - 1) / pmm::FRAME_SIZE;
            let base = match pmm::alloc_contiguous(frames) {
                Some(a) => a,
                None => {
                    HEAP_LOCK.unlock(_if_was);
                    return core::ptr::null_mut();
                }
            };
            let next = base as usize;
            let end = next + frames * pmm::FRAME_SIZE;
            let aligned = (next + align - 1) & !(align - 1);
            BUMP.next = aligned + size;
            BUMP.end = end;
            HEAP_LOCK.unlock(_if_was);
            return aligned as *mut u8;
        }

        BUMP.next = aligned + size;
        HEAP_LOCK.unlock(_if_was);
        aligned as *mut u8
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // bump allocator: no-op
    }
}

#[global_allocator]
pub static ALLOC: BumpAlloc = BumpAlloc;

/// Force heap initialisation so the first `alloc` never runs during an early
/// interrupt-free window; also lets us assert the heap really works.
pub fn selftest() -> bool {
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    let b = Box::new(0x1234_5678u64);
    let mut v: Vec<u32> = Vec::new();
    for i in 0..1000 {
        v.push(i);
    }
    let ok = *b == 0x1234_5678 && v.len() == 1000 && v[999] == 999;
    drop(b);
    drop(v);
    ok
}
