//! capd server (safe Rust): IDL-generated interface where `getcap` returns a
//! capability. On request it creates an Endpoint and returns CapSlot for it; the
//! generated dispatch_cap + libeasy serve_caps transfer the cap in the reply.
#![no_std]
#![no_main]
#![deny(unsafe_code)]

use libeasy as e;

mod capd_rpc {
    include!("../../build/capd_rpc.rs");
}
use capd_rpc::CapSlot;

const REQ_EP: u64 = 124;
const REPLY_EP: u64 = 125;

struct Capd;
impl capd_rpc::Server for Capd {
    fn ping(&mut self, x: u16) -> u32 {
        x as u32 + 1
    }
    fn getcap(&mut self, _id: u8) -> CapSlot {
        match e::create_endpoint(0x08) {
            Some(slot) => CapSlot(slot as u64),
            None => CapSlot(u64::MAX),
        }
    }
}

#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn _start() -> ! {
    e::log(0xD001); // CAPD_UP
    let svc = core::cell::RefCell::new(Capd);
    e::serve_caps(
        REQ_EP,
        REPLY_EP,
        |op, arg| capd_rpc::dispatch(&mut *svc.borrow_mut(), op, arg),
        |op, inw, out, _incap| {
            // Try the cap-returning dispatch first; fall back to wide dispatch.
            if let Some((n, cap)) = capd_rpc::dispatch_cap(&mut *svc.borrow_mut(), op, inw, out) {
                if n > 0 || cap >= 0 {
                    return Some((n, cap));
                }
            }
            capd_rpc::dispatch_v(&mut *svc.borrow_mut(), op, inw, out).map(|n| (n, -1))
        },
    )
}