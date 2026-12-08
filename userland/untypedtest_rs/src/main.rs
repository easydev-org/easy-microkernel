// untypedtest (safe Rust): exercises seL4-style untyped memory + retype.
//   1. create 4 pages of untyped memory (a capability to physical memory);
//   2. carve two 4 KiB Frame objects out of it at different offsets;
//   3. map them and write/read back to prove the retyped frames are real,
//      distinct, usable pages that the task itself decided to create.
#![no_std]
#![no_main]
#![deny(unsafe_code)]

use libeasy as e;

#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn _start() -> ! {
    let untyped = match e::untyped_create(4) {
        Some(s) => s,
        None => { e::log(0xEAB0); e::exit(1) }
    };
    // Carve two frames at offsets 0 and 0x1000.
    let f0 = match e::untyped_retype_frame(untyped, 0) {
        Some(s) => s,
        None => { e::log(0xEAB1); e::exit(1) }
    };
    let f1 = match e::untyped_retype_frame(untyped, 0x1000) {
        Some(s) => s,
        None => { e::log(0xEAB2); e::exit(1) }
    };
    // Map both; they must be distinct VAs backed by distinct physical pages.
    let va0 = match e::map_frame(f0) { Some(v) => v, None => { e::log(0xEAB3); e::exit(1) } };
    let va1 = match e::map_frame(f1) { Some(v) => v, None => { e::log(0xEAB4); e::exit(1) } };
    if va0 == va1 {
        e::log(0xEAB5); // two frames mapped to the same VA: wrong
        e::exit(1)
    }
    // Write distinct patterns and read them back (proves real, separate memory).
    unsafe {
        *(va0 as *mut u64) = 0xAAAA_0000_0000_AAAA;
        *(va1 as *mut u64) = 0xBBBB_1111_1111_BBBB;
        let r0 = *(va0 as *const u64);
        let r1 = *(va1 as *const u64);
        if r0 != 0xAAAA_0000_0000_AAAA || r1 != 0xBBBB_1111_1111_BBBB {
            e::log(0xEAB6);
            e::exit(1);
        }
    }

    // Also carve a SharedRegion from the same untyped (pages 2..4) — proves the
    // legacy SYS_REGION_CREATE can be untyped-backed (no kernel-chosen memory).
    let region = match e::region_create_from_untyped(untyped, 0x2000, 2) {
        Some(s) => s,
        None => { e::log(0xEAB7); e::exit(1) }
    };
    let rva = match e::region_map(region) {
        Some(v) => v,
        None => { e::log(0xEAB8); e::exit(1) }
    };
    unsafe {
        *(rva as *mut u64) = 0xC0DE_1234_5678_9ABC;
        if *(rva as *const u64) == 0xC0DE_1234_5678_9ABC {
            e::log(0xEA01); // UNTYPED_OK (frames + untyped-backed region both usable)
        } else {
            e::log(0xEAB9);
        }
    }
    e::exit(0)
}
