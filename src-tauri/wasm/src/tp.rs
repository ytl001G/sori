//! True peaks and the limiter's gain (src/core/loudness.js peaks / limit), the JS loops' operations in their order.
//! peaks: 4x points between samples from a 64-tap filter (three rows), skipped where nothing near is loud enough.
//! limit: a trailing min-hold of the needed gain, its moving average, a release; fed in steps, the gains come out
//! L - 1 frames behind (the JS held the whole take's arrays several times over).
use crate::js_max as max;
use std::collections::VecDeque;
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

pub(crate) const H: usize = 32; // loudness.js TP_HALF

/// out = min of the last `l` values (a monotonic queue: the limiter's hold)
struct SlideMin {
    q: VecDeque<(i64, f32)>,
    l: i64,
    j: i64,
}

impl SlideMin {
    fn new(l: usize) -> Self {
        SlideMin {
            q: VecDeque::new(),
            l: l as i64,
            j: 0,
        }
    }

    fn push(&mut self, v: f32) -> f32 {
        while self.q.back().is_some_and(|b| b.1 >= v) {
            self.q.pop_back();
        }
        self.q.push_back((self.j, v));
        if self.q[0].0 <= self.j - self.l {
            self.q.pop_front();
        }
        self.j += 1;
        self.q[0].1
    }
}

const RUN: usize = 256; // frames filtered together

/// the three in-between points after each frame of a run of `len` frames from `first` (frame i's 2 H samples start
/// at p[i]), raised into out. Tap by tap over the whole run, so the inner loop is a plain vector one; every sum still
/// adds its terms in the filter's order
fn raise(p: &[f32], first: usize, len: usize, taps: &[f64], out: &mut [f32]) {
    let (r1, rest) = taps.split_at(2 * H);
    let (r2, r3) = rest.split_at(2 * H);
    let mut acc = [[0f64; RUN]; 3];
    let [a1, a2, a3] = &mut acc;
    for (k, ((t1, t2), t3)) in r1.iter().zip(r2).zip(r3).enumerate() {
        let x = p.get(first + k..first + k + len).unwrap_or(&[]);
        for (((v, s1), s2), s3) in x
            .iter()
            .zip(a1.iter_mut())
            .zip(a2.iter_mut())
            .zip(a3.iter_mut())
        {
            let v = *v as f64;
            *s1 += v * t1;
            *s2 += v * t2;
            *s3 += v * t3;
        }
    }
    let o = out.get_mut(first..first + len).unwrap_or(&mut []);
    for (((o, a), b), c) in o.iter_mut().zip(a1.iter()).zip(a2.iter()).zip(a3.iter()) {
        *o = max(max(max(*o as f64, a.abs()), b.abs()), c.abs()) as f32;
    }
}

/// p: m + 2 H - 1 samples, the block with H - 1 before it and H after (zeros outside the take); taps: three rows
/// of 2 H; out: the m peaks so far (other channels), raised to this channel's
///
/// # Safety
/// p, taps and out hold what the line above says
#[no_mangle]
pub unsafe extern "C" fn tp_peaks(
    p: *const f32,
    m: usize,
    taps: *const f64,
    reach: f64,
    floor: f64,
    out: *mut f32,
) {
    let (p, taps, out) = (
        slice(p, m + 2 * H - 1),
        slice(taps, 6 * H),
        slice_mut(out, m),
    );
    // how many of the last 2 H samples could carry a point past the floor (|p| * reach > floor, NaN included); with
    // none the frame is quiet. The same test as the largest |p| against the floor, as rounding keeps the order
    let loud = |v: &f32| {
        let x = v.abs() as f64 * reach;
        u32::from(x > floor || x.is_nan())
    };
    let mut near = 0;
    let (mut first, mut len) = (0, 0); // the run of loud frames waiting for the filter
    for j in 0..p.len() {
        near += loud(&p[j]);
        if j >= 2 * H {
            near -= loud(&p[j - 2 * H]);
        }
        if j + 1 < 2 * H {
            continue;
        }
        let i = j + 1 - 2 * H;
        out[i] = max(out[i] as f64, p[i + H - 1].abs() as f64) as f32;
        if near == 0 {
            // no point near can pass the floor: the sample stands
            continue;
        }
        if len == RUN || (len > 0 && first + len != i) {
            raise(p, first, len, taps, out);
            len = 0;
        }
        if len == 0 {
            first = i;
        }
        len += 1;
    }
    if len > 0 {
        raise(p, first, len, taps, out);
    }
}

pub struct Lim {
    hold: SlideMin,
    ring: Vec<f32>,
    l: usize,
    j: usize,
    c: f64,
    rel: f64,
    sum: f64,
    r: f64,
}

impl Lim {
    /// the next needed gain; the gain of frame j - (L - 1) once there is one
    fn step(&mut self, need: f32) -> Option<f32> {
        let h = self.hold.push(need);
        self.sum += h as f64;
        let at = self.j % self.l; // holds hold[j - L + 1] until this step's value replaces it
        let out = (self.j + 1 >= self.l).then(|| {
            let avg = self.sum / self.l as f64;
            let first = if self.l == 1 {
                h
            } else {
                self.ring[(self.j + 1) % self.l]
            };
            self.sum -= first as f64;
            self.r = if avg < self.r {
                avg
            } else {
                self.r + (avg - self.r) * self.rel
            };
            self.r as f32
        });
        self.ring[at] = h;
        self.j += 1;
        out
    }

    fn run(&mut self, need: impl Iterator<Item = f32>, out: &mut [f32]) -> usize {
        let mut made = 0;
        for v in need {
            if let Some(g) = self.step(v) {
                out[made] = g;
                made += 1;
            }
        }
        made
    }
}

/// l: the hold and average length in frames; c: the ceiling; rel: the release's step
#[no_mangle]
pub extern "C" fn lim_new(l: usize, c: f64, rel: f64) -> *mut Lim {
    let l = l.max(1);
    Box::into_raw(Box::new(Lim {
        hold: SlideMin::new(l),
        ring: vec![0.0; l],
        l,
        j: 0,
        c,
        rel,
        sum: 0.0,
        r: 1.0,
    }))
}

/// the next n peaks; returns how many gains it wrote to out (at most n)
///
/// # Safety
/// h came from lim_new and is not ended; pk holds n floats; out has room for n
#[no_mangle]
pub unsafe extern "C" fn lim_push(h: *mut Lim, pk: *const f32, n: usize, out: *mut f32) -> usize {
    let (s, c) = (&mut *h, (*h).c);
    let need = |&p: &f32| {
        if p as f64 > c {
            (c / p as f64) as f32
        } else {
            1.0
        }
    };
    s.run(slice(pk, n).iter().map(need), slice_mut(out, n))
}

/// the last L - 1 gains; frees the handle
///
/// # Safety
/// h came from lim_new and is not ended; out has room for L - 1
#[no_mangle]
pub unsafe extern "C" fn lim_end(h: *mut Lim, out: *mut f32) -> usize {
    let mut s = Box::from_raw(h);
    let tail = s.l - 1;
    s.run(std::iter::repeat_n(1.0, tail), slice_mut(out, tail))
}
