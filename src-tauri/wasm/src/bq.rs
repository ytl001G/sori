//! Biquad filters in series (src/core/effects.js runBiquads: EQ, K-weighting, the de-esser's split, hum notches).
//! The JS loop's operations in its order: the filter's memory is double, every stage's output is stored as float32
//! and that is what the next stage reads. The state lives with the caller, so a channel is fed in steps.
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

/// x: n samples, filtered in place; coefs: b0 b1 b2 a1 a2 per stage; state: x1 x2 y1 y2 per stage (zeros at start)
///
/// # Safety
/// x holds n floats, coefs 5 doubles a stage, state 4 doubles a stage
#[no_mangle]
pub unsafe extern "C" fn bq_run(
    x: *mut f32,
    n: usize,
    coefs: *const f64,
    stages: usize,
    state: *mut f64,
) {
    let (x, coefs, state) = (
        slice_mut(x, n),
        slice(coefs, 5 * stages),
        slice_mut(state, 4 * stages),
    );
    for (c, s) in coefs
        .as_chunks::<5>()
        .0
        .iter()
        .zip(state.as_chunks_mut::<4>().0)
    {
        let (b0, b1, b2, a1, a2) = (c[0], c[1], c[2], c[3], c[4]);
        let (mut x1, mut x2, mut y1, mut y2) = (s[0], s[1], s[2], s[3]);
        for v in x.iter_mut() {
            let i = *v as f64;
            let o = b0 * i + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, i, y1, o);
            *v = o as f32;
        }
        *s = [x1, x2, y1, y2];
    }
}
