//! Noise reduction's frame loop (src/core/effects.js noiseReduce / noiseProfile): 2048-sample Hann frames every 512,
//! a spectral gate against the noise profile, overlap-add. The transforms are realfft's (real in, real out: half the
//! work of a complex one); the result is at most 3e-8 from the old fft.js port's (test/unit/effects.js). A channel is
//! fed in steps (a handle, as sha1): memory stays one step whatever the take's length.
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};
use std::sync::Arc;

pub(crate) const N: usize = 2048;
pub(crate) const HOP: usize = 512;
const K: usize = N / 2 + 1;

/// a planned transform of the frame length: forward (real in) and inverse (real out), with their scratch
struct Stft {
    fwd: Arc<dyn RealToComplex<f64>>,
    inv: Arc<dyn ComplexToReal<f64>>,
    hann: Vec<f32>,
    frame: Vec<f64>,
    spec: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
}

impl Stft {
    /// hann: the window (N floats, made in JS); a copy: a handle keeps its own (JS frees its blocks when it likes)
    fn new(hann: &[f32]) -> Self {
        let mut plan = RealFftPlanner::<f64>::new();
        let (fwd, inv) = (plan.plan_fft_forward(N), plan.plan_fft_inverse(N));
        let scratch = vec![Complex::default(); fwd.get_scratch_len().max(inv.get_scratch_len())];
        Stft {
            fwd,
            inv,
            hann: hann.to_vec(),
            frame: vec![0.0; N],
            spec: vec![Complex::default(); K],
            scratch,
        }
    }

    /// the windowed frame's spectrum (bins 0..=N/2) into spec. The lengths are the planned ones, so the transform
    /// has nothing to refuse
    fn forward(&mut self, x: &[f32]) {
        for ((f, &v), &w) in self.frame.iter_mut().zip(x).zip(&self.hann) {
            *f = v as f64 * w as f64;
        }
        let _ = self
            .fwd
            .process_with_scratch(&mut self.frame, &mut self.spec, &mut self.scratch);
    }

    /// spec back to N real samples (not divided by N) into out; spec is used up
    fn inverse(&mut self, out: &mut [f64]) {
        // a real signal's first and last bins have no imaginary part (the gate only scales them)
        self.spec[0].im = 0.0;
        self.spec[K - 1].im = 0.0;
        let _ = self
            .inv
            .process_with_scratch(&mut self.spec, out, &mut self.scratch);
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
        for (((m, g), s), &lim) in self
            .mag
            .iter_mut()
            .zip(&mut self.g)
            .zip(spec.iter())
            .zip(&self.limit)
        {
            *m = (0.5 * *m as f64 + 0.5 * (s.re * s.re + s.im * s.im).sqrt()) as f32;
            *g = if *m as f64 > lim { 1.0 } else { self.floor };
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
            spec[k] *= v;
        }
    }

    /// every whole frame waiting in buf; the finished samples go to out
    fn run(&mut self, out: &mut [f32]) -> usize {
        let (mut at, mut made) = (0, 0);
        while at + N <= self.buf.len() {
            self.stft.forward(&self.buf[at..at + N]);
            self.gate();
            self.stft.inverse(&mut self.res);
            for ((o, &r), &w) in self.ola.iter_mut().zip(&self.res).zip(&self.stft.hann) {
                // the inverse's 1 / N, and hann^2 at hop N/4 sums to 1.5
                *o = (*o as f64 + r / N as f64 * w as f64 / 1.5) as f32;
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
/// hann holds N floats, profile N / 2 + 1 doubles
#[no_mangle]
pub unsafe extern "C" fn nr_new(
    hann: *const f32,
    profile: *const f64,
    th: f64,
    floor: f64,
) -> *mut Nr {
    Box::into_raw(Box::new(Nr {
        stft: Stft::new(slice(hann, N)),
        res: vec![0.0; N],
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
/// hann as nr_new; x holds n floats; mag N / 2 + 1 doubles
#[no_mangle]
pub unsafe extern "C" fn nr_profile(
    hann: *const f32,
    x: *const f32,
    n: usize,
    mag: *mut f64,
) -> usize {
    let mut st = Stft::new(slice(hann, N));
    let (x, mag) = (slice(x, n), slice_mut(mag, K));
    let mut frames = 0;
    while frames * HOP + N <= n {
        st.forward(&x[frames * HOP..frames * HOP + N]);
        for (m, s) in mag.iter_mut().zip(&st.spec) {
            *m += (s.re * s.re + s.im * s.im).sqrt();
        }
        frames += 1;
    }
    frames
}
