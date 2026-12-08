// AUTO-GENERATED from calc.idl by idlgen — do not edit.
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}
pub fn pack_Point(s: Point) -> u32 {
    let mut v: u32 = 0;
    v |= ((s.x as u32) & 0xFFFF) << 16;
    v |= (s.y as u32) & 0xFFFF;
    v
}
pub fn unpack_Point(v: u32) -> Point {
    let mut s = Point::default();
    s.x = ((v >> 16) & 0xFFFF) as u16;
    s.y = (v & 0xFFFF) as u16;
    s
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Op {
    Add = 1,
    Mul = 2,
    Div = 3,
    Norm = 4,
    Make = 5,
    Dist2 = 6,
    Stop = 0,
}
impl Op { pub fn code(self) -> u32 { self as u32 } }

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Error {
    DivByZero = 1,
}

/// A capability slot handle transferred over RPC.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct CapSlot(pub u64);
pub fn args_add(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_add(v: u32) -> (u16, u16) {
    (((v >> 16) & 0xFFFF) as u32 as u16, (v & 0xFFFF) as u32 as u16)
}

pub fn args_mul(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_mul(v: u32) -> (u16, u16) {
    (((v >> 16) & 0xFFFF) as u32 as u16, (v & 0xFFFF) as u32 as u16)
}

pub fn args_div(a: u16, b: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((a as u32) & 0xFFFF) << 16;
    v |= (b as u32) & 0xFFFF;
    v
}
pub fn split_div(v: u32) -> (u16, u16) {
    (((v >> 16) & 0xFFFF) as u32 as u16, (v & 0xFFFF) as u32 as u16)
}

pub fn args_norm(p: Point) -> u32 {
    let mut v: u32 = 0;
    v |= pack_Point(p) & 0xFFFFFFFF;
    v
}
pub fn split_norm(v: u32) -> (Point,) {
    (unpack_Point((v & 0xFFFFFFFF) as u32),)
}

pub fn args_make(x: u16, y: u16) -> u32 {
    let mut v: u32 = 0;
    v |= ((x as u32) & 0xFFFF) << 16;
    v |= (y as u32) & 0xFFFF;
    v
}
pub fn split_make(v: u32) -> (u16, u16) {
    (((v >> 16) & 0xFFFF) as u32 as u16, (v & 0xFFFF) as u32 as u16)
}

pub fn enc_dist2(p: Point, q: Point) -> [u64; 2] {
    let mut w = [0u64; 2];
    w[0] = pack_Point(p) as u64;
    w[1] = pack_Point(q) as u64;
    w
}
pub fn dec_dist2(w: &[u64]) -> u32 {
    w[0] as u32
}

pub fn write_val_u32(v: u32, out: &mut [u64]) -> usize {
    out[0] = v as u64;
    1
}

pub trait Client {
    fn rpc(&self, op: u32, arg: u32) -> u64;
    fn rpc_v(&self, op: u32, in_words: &[u64], out: &mut [u64]) -> usize;
    fn rpc_v_caps(&self, op: u32, in_words: &[u64], in_caps: &[usize], out: &mut [u64], out_caps: &mut [usize]) -> usize;
    fn add(&self, a: u16, b: u16) -> u32 {
        let reply = self.rpc(Op::Add.code(), args_add(a, b));
        reply as u32
    }
    fn mul(&self, a: u16, b: u16) -> u32 {
        let reply = self.rpc(Op::Mul.code(), args_mul(a, b));
        reply as u32
    }
    fn div(&self, a: u16, b: u16) -> Result<u16, Error> {
        let reply = self.rpc(Op::Div.code(), args_div(a, b));
        #[allow(unreachable_patterns)]
        match ::libeasy::reply_status(reply) {
            0 => Ok(::libeasy::reply_value(reply) as u16),
            1 => Err(Error::DivByZero),
            _ => Err(Error::DivByZero),
        }
    }
    fn norm(&self, p: Point) -> u32 {
        let reply = self.rpc(Op::Norm.code(), args_norm(p));
        reply as u32
    }
    fn make(&self, x: u16, y: u16) -> Point {
        let reply = self.rpc(Op::Make.code(), args_make(x, y));
        unpack_Point(reply as u32)
    }
    fn dist2(&self, p: Point, q: Point) -> u32 {
        let inw = enc_dist2(p, q);
        let mut out = [0u64; ::libeasy::MSG_WORDS];
        let n = self.rpc_v(Op::Dist2.code(), &inw, &mut out);
        if n == 0 { return Default::default(); }
        dec_dist2(&out[..n])
    }
    fn stop(&self) { let _ = self.rpc(Op::Stop.code(), 0); }
}

pub trait Server {
    fn add(&mut self, a: u16, b: u16) -> u32;
    fn mul(&mut self, a: u16, b: u16) -> u32;
    fn div(&mut self, a: u16, b: u16) -> Result<u16, Error>;
    fn norm(&mut self, p: Point) -> u32;
    fn make(&mut self, x: u16, y: u16) -> Point;
    fn dist2(&mut self, p: Point, q: Point) -> u32;
    fn stop(&mut self) {}
}

/// Dispatch a single-word request (narrow methods); None = stop.
pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64> {
    match op {
        1 => { let t = split_add(arg); Some((s.add(t.0, t.1) as u64)) },
        2 => { let t = split_mul(arg); Some((s.mul(t.0, t.1) as u64)) },
        3 => { let t = split_div(arg); let r = s.div(t.0, t.1); Some(match r { Ok(v) => ::libeasy::reply_ok((v as u64)), Err(e) => ::libeasy::reply_err(e as u8) }) },
        4 => { let t = split_norm(arg); Some((s.norm(t.0) as u64)) },
        5 => { let t = split_make(arg); Some(pack_Point(s.make(t.0, t.1)) as u64) },
        0 => { s.stop(); None },
        _ => Some(::libeasy::reply_err(255)),
    }
}

/// Dispatch a multi-word request (wide methods); writes reply words into out,
/// returns Some(out_len) or None to stop. in_words excludes the opcode.
pub fn dispatch_v<S: Server>(s: &mut S, op: u32, inw: &[u64], out: &mut [u64]) -> Option<usize> {
    match op {
        6 => {
            let p = unpack_Point(inw[0] as u32);
            let q = unpack_Point(inw[1] as u32);
            let v = s.dist2(p, q);
            Some(write_val_u32(v, out))
        }
        _ => Some(0),
    }
}

