//! The compressor's loop (src/core/effects.js compressor): stereo-linked peak level, soft knee, gain smoothed in dB
//! with attack / release, no lookahead. Rust's log10 and exp, not the engine's: the gain differs from the old JS
//! loop's only far under hearing (test/unit/effects.js holds it to that). The state lives with the caller, so a
//! take is fed in steps.
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

/// x: `chans` blocks of n samples (one per channel), scaled in place; p: threshold ratio knee makeup (dB, -, dB, dB)
/// and the attack and release coefficients; env: the smoothed gain reduction in dB (0 at start), carried on
///
/// # Safety
/// x holds chans * n floats, p 6 doubles, env 1 double
#[no_mangle]
pub unsafe extern "C" fn cp_run(x: *mut f32, n: usize, chans: usize, p: *const f64, env: *mut f64) {
    if n == 0 {
        return;
    }
    let (x, p, env) = (slice_mut(x, chans * n), slice(p, 6), &mut *env);
    let [threshold, ratio, knee, makeup, ca, cr] = [p[0], p[1], p[2], p[3], p[4], p[5]];
    let slope = 1.0 - 1.0 / ratio;
    // the louder channel's level per sample (a NaN never wins, as in the JS loop), then its gain
    let mut gain = vec![0f64; n];
    for c in x.chunks_exact(n) {
        for (l, v) in gain.iter_mut().zip(c) {
            let v = v.abs() as f64;
            if v > *l {
                *l = v;
            }
        }
    }
    let mut e = *env;
    for g in gain.iter_mut() {
        let over = 20.0 * (*g + 1e-9).log10() - threshold;
        let gr = if 2.0 * over > knee {
            over * slope
        } else if 2.0 * over.abs() <= knee {
            slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
        } else {
            0.0
        };
        e = if gr > e {
            ca * e + (1.0 - ca) * gr
        } else {
            cr * e + (1.0 - cr) * gr
        };
        // 10^(dB / 20) as an exp: a pow per sample was the old loop's largest cost
        *g = ((makeup - e) * (std::f64::consts::LN_10 / 20.0)).exp();
    }
    *env = e;
    for c in x.chunks_exact_mut(n) {
        for (v, g) in c.iter_mut().zip(&gain) {
            *v = (*v as f64 * g) as f32;
        }
    }
}
