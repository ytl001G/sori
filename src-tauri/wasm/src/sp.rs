//! The spectrogram's columns (src/core/spectro.js): a Hann frame of the mono mix every 512 samples, its spectrum,
//! and per picture row the largest power among the row's bins. The JS turns the powers into the picture's bytes
//! (the logarithm is the engine's).
use crate::fft::Fft;
use std::slice::{from_raw_parts as slice, from_raw_parts_mut as slice_mut};

const N: usize = 1024;
const HOP: usize = 512;

/// x0, x1: (count - 1) * HOP + N samples (zeros outside the sound; x1 = x0 for mono); bins: rows pairs [lo, hi) of
/// FFT bins under N / 2; out: count * rows powers
///
/// # Safety
/// table holds 2 N doubles, hann N floats, the others what the line above says; count is at least 1
#[no_mangle]
pub unsafe extern "C" fn sp_run(
    table: *const f64,
    hann: *const f32,
    x0: *const f32,
    x1: *const f32,
    count: usize,
    bins: *const u32,
    rows: usize,
    out: *mut f64,
) {
    let (fft, hann, len) = (
        Fft::new(N, slice(table, 2 * N).to_vec()), // the transform keeps its own table (a few KB)
        slice(hann, N),
        (count - 1) * HOP + N,
    );
    let (x0, x1, bins, out) = (
        slice(x0, len),
        slice(x1, len),
        slice(bins, 2 * rows),
        slice_mut(out, count * rows),
    );
    let (mut frame, mut spec) = (vec![0f64; N], vec![0f64; 2 * N]);
    for (c, row) in out.chunks_exact_mut(rows).enumerate() {
        let s = c * HOP;
        for i in 0..N {
            frame[i] = (x0[s + i] as f64 + x1[s + i] as f64) * 0.5 * hann[i] as f64;
        }
        fft.real(&mut spec, &frame);
        for (r, m) in row.iter_mut().enumerate() {
            *m = 0.0;
            for k in bins[2 * r] as usize..(bins[2 * r + 1] as usize).min(N / 2) {
                let p = spec[2 * k] * spec[2 * k] + spec[2 * k + 1] * spec[2 * k + 1];
                if p > *m {
                    *m = p;
                }
            }
        }
    }
}
