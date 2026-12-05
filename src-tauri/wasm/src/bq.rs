//! Biquad filters in series (src/core/effects.js runBiquads: EQ, K-weighting, the de-esser's split, hum notches).
//! The JS loop's operations in its order: the filter's memory is double, every stage's output is stored as float32
//! and that is what the next stage reads. The state lives with the caller, so a channel is fed in steps.
//! Stages run side by side over each sample: the same operations, so the same bits.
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
    let (c, s) = (coefs.as_chunks::<5>().0, state.as_chunks_mut::<4>().0);
    // up to 4 stages in one pass, each sample through all of them: the stages' recurrences overlap (one alone waits
    // on its own last result); more stages go in groups of 4
    for (c, s) in c.chunks(4).zip(s.chunks_mut(4)) {
        match (c, s) {
            ([c0], [s0]) => run([*c0], [s0], x),
            ([c0, c1], [s0, s1]) => run([*c0, *c1], [s0, s1], x),
            ([c0, c1, c2], [s0, s1, s2]) => run([*c0, *c1, *c2], [s0, s1, s2], x),
            ([c0, c1, c2, c3], [s0, s1, s2, s3]) => run([*c0, *c1, *c2, *c3], [s0, s1, s2, s3], x),
            _ => {} // chunks of 1 to 4, coefs and state the same count
        }
    }
}

/// S stages in series over x: the JS loop's operations per stage (double memory, every output stored as float32,
/// and that is what the next stage reads), sample by sample
fn run<const S: usize>(c: [[f64; 5]; S], state: [&mut [f64; 4]; S], x: &mut [f32]) {
    let mut m = state.each_ref().map(|s| **s);
    for v in x.iter_mut() {
        let mut i = *v;
        for ([b0, b1, b2, a1, a2], [x1, x2, y1, y2]) in c.iter().zip(m.iter_mut()) {
            let f = i as f64;
            let o = b0 * f + b1 * *x1 + b2 * *x2 - a1 * *y1 - a2 * *y2;
            (*x2, *x1, *y2, *y1) = (*x1, f, *y1, o);
            i = o as f32;
        }
        *v = i;
    }
    for (s, v) in state.into_iter().zip(m) {
        *s = v;
    }
}
