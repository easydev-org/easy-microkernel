//! libeasy — safe Rust user-space runtime for the easyos microkernel.
//!
//! This is the *only* place unsafe lives in user space. It wraps the `int 0x80`
//! syscall ABI behind typed, safe APIs, so servers can be written with
//! `#![forbid(unsafe_code)]`. The unsafe here is small and auditable: raw syscall
//! asm, and the shared-page slice construction (whose safety is documented).
//!
//! Build: `rustc --edition 2021 --target x86_64-unknown-none -C panic=abort
//! -C relocation-model=static ...` (see userland/build.sh). Link with
//! `-Ttext-segment=0x8000000000`, entry `_start`.

#![no_std]
#![allow(dead_code)]

pub mod sys {
    //! Syscall numbers (mirror of src/idt.rs; ABI v1).
    pub const LOG: u64 = 1;
    pub const EXIT: u64 = 2;
    pub const SEND: u64 = 10;
    pub const RECV: u64 = 11;
    pub const GRANT: u64 = 12;
    pub const OBJ_CREATE: u64 = 20;
    pub const OBJ_DESTROY: u64 = 21;
    pub const CAP_COUNT: u64 = 22;
    pub const SHARED_MAP: u64 = 24;
    pub const PUTS: u64 = 27;
    pub const CONSOLE_PUT: u64 = 28;
    pub const CAP_FIND: u64 = 32;
    pub const CAP_LAST: u64 = 33;
    pub const SEND_CAPS: u64 = 34;
    pub const DEVICE_MAP: u64 = 40;
    pub const SHARED_PHYS: u64 = 41;
    pub const PLATFORM_DEVICE: u64 = 42;
    pub const SPAWN: u64 = 50;
    pub const WAIT: u64 = 51;
    pub const YIELD: u64 = 52;
    pub const SLEEP: u64 = 53;
    pub const SENDV: u64 = 55;
    pub const RECVV: u64 = 56;
    pub const PING: u64 = 57;
    pub const CALL: u64 = 58;
    pub const REGION_CREATE: u64 = 60;
    pub const REGION_MAP: u64 = 61;
    pub const REGION_PHYS: u64 = 62;
    pub const NOTIFY: u64 = 70;
    pub const WAIT_NOTIFY: u64 = 71;
    pub const IRQ_BIND: u64 = 72;
    pub const CAP_DERIVE: u64 = 73;
    pub const CAP_REVOKE: u64 = 74;
    pub const CAP_COPY: u64 = 75;
    pub const TASK_CREATE: u64 = 80;

    /// Raw syscall with up to 3 arguments. The single unsafe primitive.
    #[inline]
    pub unsafe fn raw3(n: u64, a: u64, b: u64, c: u64) -> u64 {
        let r: u64;
        core::arch::asm!(
            "int $0x80",
            inlateout("rax") n => r,
            in("rdi") a, in("rsi") b, in("rdx") c,
            lateout("rcx") _, lateout("r11") _,
            options(nostack),
        );
        r
    }
}

pub use sys as nr;

/// Panic handler for no_std user programs: log and exit non-zero (a faulting
/// server must not take the system down; the kernel kills only this task).
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    unsafe { sys::raw3(sys::LOG, 0xDEAD_0000, 0, 0) };
    unsafe { sys::raw3(sys::EXIT, 1, 0, 0) };
    loop {}
}

// ---- Safe wrappers (servers call these; no unsafe needed above this line) ----

/// Emit a diagnostic tag to the kernel log (the SYS_LOG self-test hook).
pub fn log(tag: u64) {
    unsafe { sys::raw3(sys::LOG, tag, 0, 0) };
}

/// Write one character to the console (kernel arch primitive).
pub fn console_put(c: u8) {
    unsafe { sys::raw3(sys::CONSOLE_PUT, c as u64, 0, 0) };
}

/// Write a string via the one-byte console primitive (policy stays in user space:
/// callers own buffering/serialization; this is just the sink).
pub fn console_write(s: &[u8]) {
    for &b in s {
        console_put(b);
    }
}

/// Exit the current task with `code`.
pub fn exit(code: i64) -> ! {
    unsafe { sys::raw3(sys::EXIT, code as u64, 0, 0) };
    loop {}
}

/// Yield the CPU.
pub fn yield_now() {
    unsafe { sys::raw3(sys::YIELD, 0, 0, 0) };
}

/// Sleep `ticks` timer ticks.
pub fn sleep(ticks: u64) {
    unsafe { sys::raw3(sys::SLEEP, ticks, 0, 0) };
}

/// Blocking send of a single word to endpoint `ep` (no cap transfer).
pub fn send(ep: u64, word: u64) {
    unsafe { sys::raw3(sys::SEND, ep, word, u64::MAX) };
}

/// Blocking receive of one word from endpoint `ep`.
pub fn recv(ep: u64) -> u64 {
    unsafe { sys::raw3(sys::RECV, ep, 0, 0) }
}

/// Atomic Call: send `word` on `send_ep`, receive the reply on `reply_ep`.
pub fn call(send_ep: u64, reply_ep: u64, word: u64) -> u64 {
    unsafe { sys::raw3(sys::CALL, send_ep, reply_ep, word) }
}

/// Map the shared page behind `cap_slot`; returns the base address, or None.
pub fn map_shared(cap_slot: usize) -> Option<usize> {
    let va = unsafe { sys::raw3(sys::SHARED_MAP, cap_slot as u64, 0, 0) };
    if va == u64::MAX || va == 0 {
        None
    } else {
        Some(va as usize)
    }
}

/// A shared page mapped into this task. Constructing one requires a cap slot that
/// refers to a SharedPage; the resulting `bytes`/`bytes_mut` are safe to use for
/// the life of the `SharedPage` (the kernel keeps the frame mapped until the
/// task exits). The single unsafe (raw pointer) is here, with its invariant:
/// the kernel guarantees the mapping is valid and page-sized.
pub struct SharedPage {
    base: *mut u8,
    len: usize,
}

impl SharedPage {
    /// Map a shared-page capability (slot) into this task. `len` is the usable
    /// byte count (page size = 4096).
    pub fn map(cap_slot: usize, len: usize) -> Option<SharedPage> {
        let base = map_shared(cap_slot)? as *mut u8;
        Some(SharedPage { base, len })
    }

    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: the kernel mapped a valid page at `base` for at least `len`.
        unsafe { core::slice::from_raw_parts(self.base, self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: as above; exclusive access via &mut self.
        unsafe { core::slice::from_raw_parts_mut(self.base, self.len) }
    }

    pub fn base(&self) -> usize {
        self.base as usize
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

/// Spawn a child from an ELF image in this task's memory. Returns child tid.
pub fn spawn(image: &[u8]) -> Option<usize> {
    let t = unsafe { sys::raw3(sys::SPAWN, image.as_ptr() as u64, image.len() as u64, 0) };
    if t == u64::MAX {
        None
    } else {
        Some(t as usize)
    }
}

/// Wait for child `tid`; returns its exit code.
pub fn wait(tid: usize) -> i64 {
    (unsafe { sys::raw3(sys::WAIT, tid as u64, 0, 0) }) as i64
}

/// Number of capabilities this task holds.
pub fn cap_count() -> u64 {
    unsafe { sys::raw3(sys::CAP_COUNT, 0, 0, 0) }
}

/// Create a Notification object; returns its capability slot, or None.
pub fn create_notification(rights: u8) -> Option<usize> {
    let s = unsafe { sys::raw3(sys::OBJ_CREATE, 5 /*Notification type*/, rights as u64, 0) };
    if s == u64::MAX { None } else { Some(s as usize) }
}

/// Bind IRQ `irq` to the notification capability in `notif_slot`. Returns success.
pub fn irq_bind(notif_slot: usize, irq: u8) -> bool {
    (unsafe { sys::raw3(sys::IRQ_BIND, notif_slot as u64, irq as u64, 0) }) == 0
}

/// Block until the notification in `notif_slot` is signaled.
pub fn wait_notify(notif_slot: usize) {
    unsafe { sys::raw3(sys::WAIT_NOTIFY, notif_slot as u64, 0, 0) };
}