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
    let map_ok = unsafe {
        *(va0 as *mut u64) = 0xAAAA_0000_0000_AAAA;
        *(va1 as *mut u64) = 0xBBBB_1111_1111_BBBB;
        let r0 = *(va0 as *const u64);
        let r1 = *(va1 as *const u64);
        r0 == 0xAAAA_0000_0000_AAAA && r1 == 0xBBBB_1111_1111_BBBB
    };
    // VSpace unmap: unmap f1 and confirm its mapping is gone (no longer present).
    let unmap_ok = {
        let cleared = e::unmap_frame(f1);
        // Reading va1 now faults; instead infer success from the cleared count.
        cleared >= 1
    };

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
    let content_ok = unsafe {
        *(rva as *mut u64) = 0xC0DE_1234_5678_9ABC;
        *(rva as *const u64) == 0xC0DE_1234_5678_9ABC
    };

    // Retype-on-demand semantics: re-retyping an already-subdivided page (offset 0
    // and 0x2000 are used) MUST fail — no overlapping typed objects.
    let overlap_refused = e::untyped_retype_frame(untyped, 0).is_none()
        && e::region_create_from_untyped(untyped, 0x2000, 1).is_none();

    // Reclaim: destroy the region at 0x2000, after which that page can be retyped
    // again (offset 0x2000 page 2 succeeds).
    let reclaim_ok = {
        // destroy via SYS_OBJ_DESTROY needs the object id; region cap -> objid.
        let oid = e::cap_objid(region).unwrap_or(u64::MAX);
        let freed = if oid != u64::MAX { e::obj_destroy(oid) } else { 0 };
        let again = e::untyped_retype_frame(untyped, 0x2000);
        freed > 0 && again.is_some()
    };

    if content_ok && overlap_refused && reclaim_ok && map_ok && unmap_ok {
        e::log(0xEA01); // UNTYPED_OK: retype + reclaim + map/unmap (VSpace)
    } else {
        e::log(0xEAB9);
    }
    e::exit(0)
}
