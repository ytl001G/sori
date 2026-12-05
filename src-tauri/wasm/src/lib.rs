//! SHA-1 for the screen (src/core/sha1.js), which has no Node crypto: plain C exports over linear memory, no
//! bindgen. A hasher is a handle (sha1_new); JS copies bytes into a block from alloc and feeds them in steps, so
//! memory stays one step whatever the blob's size. Several hashers can be open at once (an idle-time blob hash and
//! a backup group name).
use std::alloc::{alloc as raw_alloc, dealloc, Layout};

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
