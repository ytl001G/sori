//! The de-esser's sample loop (src/core/voice.js deess): two followers (the high band, the whole sound) and a gain
//! on the high band, the JS loop's operations in its order. The gain needs a logarithm and a power, which must be
//! the engine's own to give its bits (imported); they are only called between "no ㅅ" and "all ㅅ": below and above
//! the gain is a constant the JS side worked out with the same formula.
use crate::js_max;
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

#[link(wasm_import_module = "math")]
extern "C" {
    #[link_name = "log10"]
    fn js_log10(x: f64) -> f64;
    #[link_name = "pow"]
    fn js_pow(x: f64, y: f64) -> f64;
}
// unsafe: Rust cannot check a function another module (here JS's Math) provides. These take and give numbers only,
// so no memory is at risk
fn log10(x: f64) -> f64 {
    unsafe { js_log10(x) }
}
fn pow(x: f64, y: f64) -> f64 {
    unsafe { js_pow(x, y) }
}

// the high band against the whole sound: under LOW the level is under DEESS.start (-12 dB = 0.2512), over HIGH it is
// over DEESS.full (-3 dB = 0.7079); the margins are far wider than a logarithm's last bit
const LOW: f64 = 0.25;
const HIGH: f64 = 0.71;

struct K {
    ca: f64,
    cr: f64,
    floor: f64,
    start: f64,
    span: f64,
    amount: f64,
    none: f64,
    all: f64,
}

fn gain(eh: f64, ef: f64, k: &K) -> f64 {
    if ef < k.floor {
        return 1.0;
    }
    let ratio = (eh + 1e-9) / (ef + 1e-9);
    if ratio < LOW {
        return k.none;
    }
    if ratio > HIGH {
        return k.all;
    }
    let d = 20.0 * log10(ratio);
    let t = (d - k.start) / k.span;
    // Math.max(0, Math.min(1, t)): NaN stays NaN
    let t = if t.is_nan() { t } else { t.clamp(0.0, 1.0) };
    pow(10.0, -k.amount * t / 20.0)
}

/// x, hi, lo: c channels of n frames, one after another; lo becomes the result (lo + gain * hi).
/// state: the two followers (zeros at start); consts: attack and release coefficients, the floor (linear),
/// DEESS.start, DEESS.full - DEESS.start, amount, the gain with no ㅅ, the gain with all ㅅ
///
/// # Safety
/// x, hi, lo hold c * n floats; state 2 doubles; consts 8
#[no_mangle]
pub unsafe extern "C" fn de_run(
    x: *const f32,
    hi: *const f32,
    lo: *mut f32,
    c: usize,
    n: usize,
    state: *mut f64,
    consts: *const f64,
) {
    let (x, hi, lo) = (slice(x, c * n), slice(hi, c * n), slice_mut(lo, c * n));
    let (state, k) = (slice_mut(state, 2), slice(consts, 8));
    let k = K {
        ca: k[0],
        cr: k[1],
        floor: k[2],
        start: k[3],
        span: k[4],
        amount: k[5],
        none: k[6],
        all: k[7],
    };
    let (mut eh, mut ef) = (state[0], state[1]);
    for i in 0..n {
        let (mut h, mut v) = (0f64, 0f64);
        for ch in 0..c {
            h = js_max(h, hi[ch * n + i].abs() as f64);
            v = js_max(v, x[ch * n + i].abs() as f64);
        }
        eh = if h > eh {
            k.ca * eh + (1.0 - k.ca) * h
        } else {
            k.cr * eh + (1.0 - k.cr) * h
        };
        ef = if v > ef {
            k.ca * ef + (1.0 - k.ca) * v
        } else {
            k.cr * ef + (1.0 - k.cr) * v
        };
        let g = gain(eh, ef, &k);
        for ch in 0..c {
            lo[ch * n + i] = (lo[ch * n + i] as f64 + g * hi[ch * n + i] as f64) as f32;
        }
    }
    (state[0], state[1]) = (eh, ef);
}
