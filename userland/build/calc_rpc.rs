// AUTO-GENERATED from calc.idl by idlgen — do not edit by hand.
// Shared RPC interface `calc` (included by BOTH client and server).
// Self-contained: defines opcodes, arg codecs, Client/Server traits, dispatch.

/// Interface version (bump on incompatible change; Cap'n-Proto-style).
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Op {
    Add = 1,
    Mul = 2,
    Stop = 0,
}
impl Op { pub fn code(self) -> u32 { self as u32 } }

pub fn args_add(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_add(arg: u32) -> (u16, u16) {
    (((arg >> 16) & 0xFFFF) as u16, (arg & 0xFFFF) as u16)
}

pub fn args_mul(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_mul(arg: u32) -> (u16, u16) {
    (((arg >> 16) & 0xFFFF) as u16, (arg & 0xFFFF) as u16)
}

/// Client: implement `rpc` (e.g. forward to a Session); methods are provided.
pub trait Client {
    fn rpc(&self, op: u32, arg: u32) -> u64;
    fn add(&self, a: u16, b: u16) -> u64 { self.rpc(Op::Add.code(), args_add(a, b)) }
    fn mul(&self, a: u16, b: u16) -> u64 { self.rpc(Op::Mul.code(), args_mul(a, b)) }
    fn stop(&self) { let _ = self.rpc(Op::Stop.code(), 0); }
}

/// Server: implement the typed handlers below.
pub trait Server {
    fn add(&mut self, a: u16, b: u16) -> u32;
    fn mul(&mut self, a: u16, b: u16) -> u32;
    fn stop(&mut self) {}
}

/// Dispatch one (op, arg) request to the server impl; None means stop.
pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64> {
    match op {
        1 => { let t = split_add(arg); Some(s.add(t.0, t.1) as u64) },
        2 => { let t = split_mul(arg); Some(s.mul(t.0, t.1) as u64) },
        0 => { s.stop(); None },
        _ => Some(u64::MAX),
    }
}
