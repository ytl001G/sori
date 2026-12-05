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
mod bq;
mod de;
mod fft;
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

fn layout(n: usize) -> Layout {
    Layout::from_size_align(n.max(1), 8).unwrap()
}

#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    unsafe { raw_alloc(layout(n)) }
}

/// # Safety
/// p came from alloc(n)
#[no_mangle]
pub unsafe extern "C" fn free(p: *mut u8, n: usize) {
    dealloc(p, layout(n))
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
