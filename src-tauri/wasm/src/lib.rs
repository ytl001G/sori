//! The Rust kernels of the JS core (src/core/wasm.js): plain C exports over linear memory, no bindgen. JS copies a
//! step of bytes or samples into a block from alloc and calls; what must last between steps is a handle (sha1_new,
//! nr_new, rv_new, lim_new) or a few numbers the caller keeps, so memory stays one step whatever the take's length.
//!
//! SHA-1 for the screen (src/core/sha1.js), which has no Node crypto: several hashers can be open at once (an
//! idle-time blob hash and a backup group name).
//!
//! The sound loops (nr, rv, bq, tp, de) are ports of the JS loops they replaced and give the same bits: the same
//! double operations in the same order, float32 where JS stored to a Float32Array. Anything from Math with more
//! than one correct rounding (cos, exp, pow, log10) is worked out in JS and passed in, or imported (de.rs).
//!
//! Why the exports are `unsafe extern "C"`: JS hands them addresses in the module's memory and handles from an
//! earlier call. Rust cannot check what JS put there, so making slices of them (from_raw_parts) and taking a handle
//! back (Box::from_raw) are unsafe; no safe form exists across this boundary without bindgen, which copies every
//! step. Each export does this once at its top, under its `# Safety` (what wasm.js promises); the loops are safe.
mod bq;
mod cp;
mod de;
mod nr;
mod rv;
mod sp;
mod tp;

use std::alloc::{alloc as raw_alloc, dealloc, Layout};

/// Math.max of two numbers that are not -0: NaN if either is
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b > a {
        b
    } else {
        a
    }
}

/// None: more bytes than an address can hold
fn layout(n: usize) -> Option<Layout> {
    Layout::from_size_align(n.max(1), 8).ok()
}

/// the sizes the JS side shares with these loops, so a test sees them drift apart (test/unit/effects.js):
/// 0 tp H, 1-2 nr N HOP, 3-4 sp N HOP, 5-6 rv COMBS LINES; anything else 0
#[no_mangle]
pub extern "C" fn sizes(i: u32) -> usize {
    match i {
        0 => tp::H,
        1 => nr::N,
        2 => nr::HOP,
        3 => sp::N,
        4 => sp::HOP,
        5 => rv::COMBS,
        6 => rv::LINES,
        _ => 0,
    }
}

/// a block of n bytes for JS to fill; 0 when there is no memory for it (wasm.js throws then)
#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    // unsafe: the allocator's raw form, the only one that hands out a block without an owner on the Rust side
    layout(n).map_or(std::ptr::null_mut(), |l| unsafe { raw_alloc(l) })
}

/// # Safety
/// p came from alloc(n)
#[no_mangle]
pub unsafe extern "C" fn free(p: *mut u8, n: usize) {
    if let Some(l) = layout(n) {
        dealloc(p, l)
    }
}

#[no_mangle]
pub extern "C" fn sha1_new() -> *mut sha1_smol::Sha1 {
    Box::into_raw(Box::new(sha1_smol::Sha1::new()))
}

/// # Safety
/// h came from sha1_new and is not digested yet; p holds n bytes
#[no_mangle]
pub unsafe extern "C" fn sha1_update(h: *mut sha1_smol::Sha1, p: *const u8, n: usize) {
    (*h).update(std::slice::from_raw_parts(p, n));
}

/// writes the 20 digest bytes to out and frees the hasher
///
/// # Safety
/// h came from sha1_new and is not digested yet; out holds 20 bytes
#[no_mangle]
pub unsafe extern "C" fn sha1_digest(h: *mut sha1_smol::Sha1, out: *mut u8) {
    let d = Box::from_raw(h).digest().bytes();
    std::ptr::copy_nonoverlapping(d.as_ptr(), out, 20);
}
