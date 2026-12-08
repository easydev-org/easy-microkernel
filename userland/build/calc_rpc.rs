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
    Div = 3,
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

pub fn args_div(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_div(arg: u32) -> (u16, u16) {
    (((arg >> 16) & 0xFFFF) as u16, (arg & 0xFFFF) as u16)
}

/// RPC error variants (declared via `throws` in the IDL). `Ok` is not a
/// variant; it is the success side of the returned `Result`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Error {
    DivByZero = 1,
}

/// Client: implement `rpc` (e.g. forward to a Session); methods are provided.
pub trait Client {
    fn rpc(&self, op: u32, arg: u32) -> u64;
    fn add(&self, a: u16, b: u16) -> u64 { self.rpc(Op::Add.code(), args_add(a, b)) }
    fn mul(&self, a: u16, b: u16) -> u64 { self.rpc(Op::Mul.code(), args_mul(a, b)) }
    fn div(&self, a: u16, b: u16) -> Result<u64, Error> {
        let reply = self.rpc(Op::Div.code(), args_div(a, b));
        #[allow(unreachable_patterns)]
        match ::libeasy::reply_status(reply) {
            0 => Ok(::libeasy::reply_value(reply)),
            1 => Err(Error::DivByZero),
            _ => Err(Error::DivByZero),
        }
    }
    fn stop(&self) { let _ = self.rpc(Op::Stop.code(), 0); }
}

/// Server: implement the typed handlers below.
pub trait Server {
    fn add(&mut self, a: u16, b: u16) -> u32;
    fn mul(&mut self, a: u16, b: u16) -> u32;
    fn div(&mut self, a: u16, b: u16) -> Result<u16, Error>;
    fn stop(&mut self) {}
}

/// Dispatch one (op, arg) request to the server impl; None means stop.
pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64> {
    match op {
        1 => { let t = split_add(arg); Some(s.add(t.0, t.1) as u64) },
        2 => { let t = split_mul(arg); Some(s.mul(t.0, t.1) as u64) },
        3 => { let t = split_div(arg); let r = s.div(t.0, t.1); Some(match r { Ok(v) => ::libeasy::reply_ok(v as u64), Err(e) => ::libeasy::reply_err(e as u8) }) },
        0 => { s.stop(); None },
        _ => Some(::libeasy::reply_err(255)),
    }
}
