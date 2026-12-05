//! Noise reduction's frame loop (src/core/effects.js noiseReduce / noiseProfile): 2048-sample Hann frames every 512,
//! a spectral gate against the noise profile, overlap-add. Every operation is the one the JS loop did, in its order,
//! with its float32 stores, so the sound comes out bit for bit the same. A channel is fed in steps (a handle, as
//! sha1): memory stays one step whatever the take's length.
use crate::fft::Fft;
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

const N: usize = 2048;
const HOP: usize = 512;
const K: usize = N / 2 + 1;

/// V8's Math.hypot for two numbers. V8 scales both by the larger and Kahan-sums the squares; with two numbers one
/// of the scaled values is exactly 1 and the compensation is exactly 0, which leaves this
fn hypot(x: f64, y: f64) -> f64 {
    let (a, b) = (x.abs(), y.abs());
    let (min, max) = if b > a { (a, b) } else { (b, a) };
    if max == f64::INFINITY || min == f64::INFINITY {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let n = min / max;
    (n * n + 1.0).sqrt() * max
}

#[cfg(test)]
mod tests {
    // V8's own steps, to hold the short form to
    fn v8(x: f64, y: f64) -> f64 {
        let (a, b) = (x.abs(), y.abs());
        let mut max = 0.0;
        for v in [a, b] {
            if v > max {
                max = v;
            }
        }
        if max == f64::INFINITY {
            return max;
        }
        if a.is_nan() || b.is_nan() {
            return f64::NAN;
        }
        if max == 0.0 {
            return 0.0;
        }
        let (mut sum, mut comp) = (0.0f64, 0.0f64);
        for v in [a, b] {
            let n = v / max;
            let add = n * n - comp;
            let next = sum + add;
            comp = (next - sum) - add;
            sum = next;
        }
        sum.sqrt() * max
    }

    #[test]
    fn hypot_is_v8s() {
        let mut seed = 0x9e3779b97f4a7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let specials = [
            0.0,
            -0.0,
            1.0,
            f64::INFINITY,
            f64::NAN,
            f64::MIN_POSITIVE,
            5e-324,
            f64::MAX,
        ];
        let mut pairs: Vec<(f64, f64)> = specials
            .iter()
            .flat_map(|a| specials.map(|b| (*a, b)))
            .collect();
        for i in 0..2_000_000 {
            // every bit pattern (subnormals, huge, NaN), then pairs of like size
            let (a, b) = (f64::from_bits(next()), f64::from_bits(next()));
            pairs.push(if i % 2 == 0 {
                (a, b)
            } else {
                (a, a * (next() % 1000) as f64 / 500.0)
            });
        }
        for (a, b) in pairs {
            let (got, want) = (super::hypot(a, b), v8(a, b));
            assert!(
                got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan(),
                "{a:e} {b:e}"
            );
        }
    }
}

struct Stft {
    fft: Fft,
    hann: Vec<f32>,
    frame: Vec<f64>,
    spec: Vec<f64>,
}

impl Stft {
    /// table: fft.js's trig table (2 N doubles); hann: the window (N floats); both made in JS
    /// copies: a handle keeps its own (JS frees its blocks on its own schedule)
    fn new(table: &[f64], hann: &[f32]) -> Self {
        let fft = Fft::new(N, table.to_vec());
        Stft {
            fft,
            hann: hann.to_vec(),
            frame: vec![0.0; N],
            spec: vec![0.0; 2 * N],
        }
    }

    fn forward(&mut self, x: &[f32]) {
        for i in 0..N {
            self.frame[i] = x[i] as f64 * self.hann[i] as f64;
        }
        self.fft.real(&mut self.spec, &self.frame);
        self.fft.complete_spectrum(&mut self.spec);
    }
}

pub struct Nr {
    stft: Stft,
    res: Vec<f64>,
    limit: Vec<f64>,
    floor: f32,
    prev: Vec<f32>,
    g: Vec<f32>,
    mag: Vec<f32>,
    buf: Vec<f32>,
    ola: Vec<f32>,
    skip: usize,
}

impl Nr {
    fn gate(&mut self) {
        let spec = &mut self.stft.spec;
        // time-smoothed magnitude: random noise peaks rarely cross the gate (less "musical noise")
        for k in 0..K {
            self.mag[k] =
                (0.5 * self.mag[k] as f64 + 0.5 * hypot(spec[2 * k], spec[2 * k + 1])) as f32;
            self.g[k] = if self.mag[k] as f64 > self.limit[k] {
                1.0
            } else {
                self.floor
            };
        }
        for k in 0..K {
            let (lo, hi) = (
                self.g[k.saturating_sub(1)] as f64,
                self.g[(k + 1).min(K - 1)] as f64,
            );
            let sm = 0.25 * lo + 0.5 * self.g[k] as f64 + 0.25 * hi;
            let p = self.prev[k] as f64;
            let v = if sm > p { sm } else { p * 0.5 + sm * 0.5 }; // fast open, slower close
            self.prev[k] = v as f32;
            spec[2 * k] *= v;
            spec[2 * k + 1] *= v;
            if k > 0 && k < N / 2 {
                spec[2 * (N - k)] *= v;
                spec[2 * (N - k) + 1] *= v;
            }
        }
    }

    /// every whole frame waiting in buf; the finished samples go to out
    fn run(&mut self, out: &mut [f32]) -> usize {
        let (mut at, mut made) = (0, 0);
        while at + N <= self.buf.len() {
            self.stft.forward(&self.buf[at..at + N]);
            self.gate();
            self.stft.fft.inverse(&mut self.res, &self.stft.spec);
            for i in 0..N {
                // hann^2 at hop N/4 sums to 1.5
                let add = self.res[2 * i] * self.stft.hann[i] as f64 / 1.5;
                self.ola[i] = (self.ola[i] as f64 + add) as f32;
            }
            for v in &self.ola[..HOP] {
                if self.skip > 0 {
                    self.skip -= 1;
                } else {
                    out[made] = *v;
                    made += 1;
                }
            }
            self.ola.copy_within(HOP.., 0);
            self.ola[N - HOP..].fill(0.0);
            at += HOP;
        }
        self.buf.drain(..at);
        made
    }
}

/// profile: K doubles; a bin opens above profile * th and is held at `floor` below
///
/// # Safety
/// table holds 2 N doubles, hann N floats, profile N / 2 + 1 doubles
#[no_mangle]
pub unsafe extern "C" fn nr_new(
    table: *const f64,
    hann: *const f32,
    profile: *const f64,
    th: f64,
    floor: f64,
) -> *mut Nr {
    Box::into_raw(Box::new(Nr {
        stft: Stft::new(slice(table, 2 * N), slice(hann, N)),
        res: vec![0.0; 2 * N],
        limit: slice(profile, K).iter().map(|p| p * th).collect(),
        floor: floor as f32,
        prev: vec![1.0; K],
        g: vec![0.0; K],
        mag: vec![0.0; K],
        buf: vec![0.0; N], // the zeros before the take, as the JS loop padded it
        ola: vec![0.0; N],
        skip: N,
    }))
}

/// the next n samples of the channel; returns how many finished samples it wrote to out (at most n + HOP)
///
/// # Safety
/// h came from nr_new and is not ended; p holds n floats; out has room for n + HOP
#[no_mangle]
pub unsafe extern "C" fn nr_push(h: *mut Nr, p: *const f32, n: usize, out: *mut f32) -> usize {
    let s = &mut *h;
    s.buf.extend_from_slice(slice(p, n));
    s.run(slice_mut(out, n + HOP))
}

/// the rest of the channel (at most N + HOP samples, the last ones past its end); frees the handle
///
/// # Safety
/// h came from nr_new and is not ended; out has room for N + HOP
#[no_mangle]
pub unsafe extern "C" fn nr_end(h: *mut Nr, out: *mut f32) -> usize {
    let mut s = Box::from_raw(h);
    s.buf.resize(s.buf.len() + N, 0.0);
    s.run(slice_mut(out, N + HOP))
}

/// adds the magnitude of every whole frame of x (one each HOP) to mag; returns the number of frames
///
/// # Safety
/// table and hann as nr_new; x holds n floats; mag N / 2 + 1 doubles
#[no_mangle]
pub unsafe extern "C" fn nr_profile(
    table: *const f64,
    hann: *const f32,
    x: *const f32,
    n: usize,
    mag: *mut f64,
) -> usize {
    let mut st = Stft::new(slice(table, 2 * N), slice(hann, N));
    let (x, mag) = (slice(x, n), slice_mut(mag, K));
    let mut frames = 0;
    while frames * HOP + N <= n {
        st.forward(&x[frames * HOP..frames * HOP + N]);
        for k in 0..K {
            mag[k] += hypot(st.spec[2 * k], st.spec[2 * k + 1]);
        }
        frames += 1;
    }
    frames
}
