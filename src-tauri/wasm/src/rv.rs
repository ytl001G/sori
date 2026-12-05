//! Reverb's sample loop (src/core/effects.js reverb): Freeverb, 8 lowpass-feedback combs and 4 allpasses a side. The
//! JS ran one delay line over the whole take, then the next; here a sample goes through all twelve at once (each
//! line keeps its own state and the sums are made in the same order, so the bits are the same) and the take is fed
//! in steps. Line lengths and gains are worked out in JS.
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

pub(crate) const COMBS: usize = 8;
pub(crate) const LINES: usize = 12;

struct Line {
    buf: Vec<f32>,
    idx: usize,
    store: f64,
}

pub struct Rv {
    sides: [Vec<Line>; 2],
    fbk: f64,
    damp: f64,
    wet: f64,
    dry: f64,
}

impl Rv {
    /// one input sample (the freeverb mono feed) through one side's lines: the wet sum
    fn wet(&mut self, side: usize, m: f64) -> f64 {
        let (fbk, damp) = (self.fbk, self.damp);
        let (combs, allpasses) = self.sides[side].split_at_mut(COMBS);
        let mut acc = 0f32;
        for c in combs {
            let o = c.buf[c.idx] as f64;
            c.store = o * (1.0 - damp) + c.store * damp;
            c.buf[c.idx] = (m + c.store * fbk) as f32;
            acc = (acc as f64 + o) as f32;
            c.idx = if c.idx + 1 >= c.buf.len() {
                0
            } else {
                c.idx + 1
            };
        }
        for a in allpasses {
            let (b, v) = (a.buf[a.idx] as f64, acc as f64);
            acc = (-v + b) as f32;
            a.buf[a.idx] = (v + b * 0.5) as f32;
            a.idx = if a.idx + 1 >= a.buf.len() {
                0
            } else {
                a.idx + 1
            };
        }
        acc as f64
    }
}

/// lens: the 8 comb and 4 allpass lengths of the left side, then the right's (each at least 1);
/// p: comb feedback, damping, wet gain, dry gain
///
/// # Safety
/// lens holds 24 numbers, p 4 doubles
#[no_mangle]
pub unsafe extern "C" fn rv_new(lens: *const u32, p: *const f64) -> *mut Rv {
    let (lens, p) = (slice(lens, 2 * LINES), slice(p, 4));
    let side = |s: usize| {
        let line = |&n: &u32| Line {
            buf: vec![0.0; n.max(1) as usize],
            idx: 0,
            store: 0.0,
        };
        lens[s * LINES..(s + 1) * LINES].iter().map(line).collect()
    };
    Box::into_raw(Box::new(Rv {
        sides: [side(0), side(1)],
        fbk: p[0],
        damp: p[1],
        wet: p[2],
        dry: p[3],
    }))
}

/// the next n frames (r = l for a mono take) into out_l and out_r
///
/// # Safety
/// h came from rv_new; l, r, out_l, out_r hold n floats each
#[no_mangle]
pub unsafe extern "C" fn rv_push(
    h: *mut Rv,
    l: *const f32,
    r: *const f32,
    n: usize,
    out_l: *mut f32,
    out_r: *mut f32,
) {
    let (rv, l, r) = (&mut *h, slice(l, n), slice(r, n));
    let (out_l, out_r) = (slice_mut(out_l, n), slice_mut(out_r, n));
    for i in 0..n {
        let m = ((l[i] as f64 + r[i] as f64) * 0.5 * 0.015) as f32 as f64; // freeverb input gain
        out_l[i] = (l[i] as f64 * rv.dry + rv.wet(0, m) * rv.wet * 3.0) as f32;
        out_r[i] = (r[i] as f64 * rv.dry + rv.wet(1, m) * rv.wet * 3.0) as f32;
    }
}

/// # Safety
/// h came from rv_new and is not used after
#[no_mangle]
pub unsafe extern "C" fn rv_free(h: *mut Rv) {
    drop(Box::from_raw(h));
}
