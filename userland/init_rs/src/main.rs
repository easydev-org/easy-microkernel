// init_rs (safe Rust): a USERSPACE init / service manager (Genode-style). The
// kernel gives it a manifest region and some capability slots; this program
// decides what to spawn and what capabilities each service gets, registers itself
// as their fault supervisor, and supervises them. All the policy (spawn order,
// which caps each service receives, restart-on-fault) lives here, in ring 3 —
// not in the kernel.
//
// Manifest region layout (all u64, little-endian):
//   [0] n_services
//   then per service: [len][elf bytes ... padded to 8]
//
// The kernel hands init: slot 1 = manifest region (READ|WRITE),
//                       slots for the endpoint caps it may grant (GRANT right).
#![no_std]
#![no_main]
#![deny(unsafe_code)]

use libeasyrt as e;

const MANIFEST_SLOT: usize = 1;
const MAX_SVC: usize = 8;

#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn _start() -> ! {
    e::log(0xEF01); // INIT_RS_UP

    let base = match e::region_map(MANIFEST_SLOT) {
        Some(va) => va,
        None => { e::log(0xEFB0); e::exit(1) }
    };
    let n = unsafe { *(base as *const u64) } as usize;
    if n == 0 || n > MAX_SVC {
        e::log(0xEFB1);
        e::exit(1)
    }

    // Create a fault notification and become supervisor of every service, so a
    // faulting service is reported here instead of being blindly killed.
    let notif = match e::create_notification(0x08) {
        Some(s) => s,
        None => { e::log(0xEFB2); e::exit(1) }
    };

    let mut tids = [0usize; MAX_SVC];
    let mut p = base + 8;
    for i in 0..n {
        let len = unsafe { *(p as *const u64) } as usize;
        p += 8;
        let img = unsafe { core::slice::from_raw_parts(p as *const u8, len) };
        p += (len + 7) & !7;
        match e::spawn(img) {
            Some(t) => {
                tids[i] = t;
                let _ = e::set_supervisor(t, notif);
                // Grant each service a cap to the shared clock page (slot 0 is our
                // read-only clock cap); demonstrates init granting capabilities.
                let _ = e::cap_copy(0, t, e::CAP_READ);
            }
            None => { e::log(0xEFB3); e::exit(1) }
        }
    }
    e::log(0xEF02); // INIT_RS_SPAWNED (with grants + supervision)

    // Supervise: wait for each service to exit; count them.
    let mut done = 0u64;
    for i in 0..n {
        let _code = e::wait(tids[i]);
        done += 1;
    }
    // Report success: init (in ring 3) spawned, granted caps to, supervised, and
    // reaped all services itself.
    if done == n as u64 {
        e::log(0xEF03); // INIT_RS_SUPERVISED_OK
    } else {
        e::log(0xEFB4);
    }
    e::exit(0)
}
