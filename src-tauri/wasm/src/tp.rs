//! True peaks and the limiter's gain (src/core/loudness.js peaks / limit), the JS loops' operations in their order.
//! peaks: 4x points between samples from a 64-tap filter (three rows), skipped where nothing near is loud enough.
//! limit: a trailing min-hold of the needed gain, its moving average, a release; fed in steps, the gains come out
//! L - 1 frames behind (the JS held the whole take's arrays several times over).
use crate::js_max as max;
use std::collections::VecDeque;
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

const H: usize = 32; // loudness.js TP_HALF

/// out = min of the last `l` values (monotonic queue, as loudness.js slideMin)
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

/// the three in-between points after each of four frames (their 2 H samples start at p[at]): every sum adds its
/// terms in the filter's order, and the twelve sums run side by side (one alone waits on its own last addition)
fn points(p: &[f32], at: [usize; 4], taps: &[f64]) -> [[f64; 3]; 4] {
    let (r1, rest) = taps.split_at(2 * H);
    let (r2, r3) = rest.split_at(2 * H);
    let w: [&[f32]; 4] = at.map(|i| &p[i..i + 2 * H]);
    let mut acc = [[0f64; 3]; 4];
    for k in 0..2 * H {
        for s in 0..4 {
            let v = w[s][k] as f64;
            acc[s][0] += v * r1[k];
            acc[s][1] += v * r2[k];
            acc[s][2] += v * r3[k];
        }
    }
    acc
}

fn raise(p: &[f32], todo: &[usize], taps: &[f64], out: &mut [f32]) {
    let mut at = [todo[0]; 4];
    at[..todo.len()].copy_from_slice(todo);
    for (i, [a, b, c]) in todo.iter().zip(points(p, at, taps)) {
        out[*i] = max(max(max(out[*i] as f64, a.abs()), b.abs()), c.abs()) as f32;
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
    let mut near = SlideMin::new(2 * H);
    let (mut todo, mut n) = ([0usize; 4], 0);
    for j in 0..p.len() {
        let lo = near.push(-p[j].abs()); // -max |p| over the 2 H samples a point is read from
        if j + 1 < 2 * H {
            continue;
        }
        let i = j + 1 - 2 * H;
        out[i] = max(out[i] as f64, p[i + H - 1].abs() as f64) as f32;
        let quiet = -(lo as f64) * reach <= floor; // no point near can pass the floor: the sample stands
        if quiet {
            continue;
        }
        todo[n] = i;
        n += 1;
        if n == 4 {
            raise(p, &todo, taps, out);
            n = 0;
        }
    }
    if n > 0 {
        raise(p, &todo[..n], taps, out);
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
