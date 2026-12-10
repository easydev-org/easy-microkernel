// Test-only pure shim for `libeasyrt`, so IDL-generated code (which references
// ::libeasyrt::...) compiles on the host WITHOUT the syscall asm or no_std panic
// handler. Only the pure helpers used by generated code are provided.
pub const MSG_WORDS: usize = 8;
pub const BUFFER_MAX: usize = (MSG_WORDS - 1) * 8;

#[derive(Clone, Copy)]
pub struct Buffer {
    data: [u8; BUFFER_MAX],
    len: usize,
}
impl Buffer {
    pub const fn new() -> Buffer { Buffer { data: [0; BUFFER_MAX], len: 0 } }
    pub fn from_bytes(s: &[u8]) -> Buffer {
        let mut b = Buffer::new();
        let n = s.len().min(BUFFER_MAX);
        b.data[..n].copy_from_slice(&s[..n]);
        b.len = n;
        b
    }
    pub fn as_slice(&self) -> &[u8] { &self.data[..self.len] }
    pub fn len(&self) -> usize { self.len }
}

#[inline] pub fn reply_ok(v: u64) -> u64 { v & 0x00FF_FFFF_FFFF_FFFF }
#[inline] pub fn reply_err(c: u8) -> u64 { (c as u64) << 56 }
#[inline] pub fn reply_status(r: u64) -> u8 { (r >> 56) as u8 }
#[inline] pub fn reply_value(r: u64) -> u64 { r & 0x00FF_FFFF_FFFF_FFFF }
