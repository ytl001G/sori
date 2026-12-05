//! A source's samples as packed in .vproj v4 and backups, byte for byte as src/core/audiopack.js: integers, 16-bit
//! when every sample is exactly one (lossless), else rounded to 24 bits, coded like FLAC's fixed predictors (per
//! 4096-frame block and channel the best order 0-4, residuals Rice-coded per 512 frames). |x| > 1 or NaN stays raw
//! float32. pack() decodes its own output and keeps raw float32 when it differs or is not smaller.
//! Blob: kind byte (0 raw, 16, 24), then raw floats (channel after channel) or bits.
mod codec;

use crate::{js, Error, Result};
use codec::{bad, decode_block, encode_block, Reader, Writer, BLOCK};

/// 16 when every sample is a 16-bit value, 24 when all fit in [-1, 1], else 0 (raw)
fn kind_of(chs: &[Vec<f32>]) -> u8 {
    let mut k = 16;
    for &v in chs.iter().flatten() {
        if v.is_nan() || v.abs() > 1.0 {
            return 0;
        }
        if k == 16 && (f64::from(v) * 32768.0).fract() != 0.0 {
            k = 24;
        }
    }
    k
}

fn raw(chs: &[Vec<f32>]) -> Vec<u8> {
    let mut out = vec![0u8];
    for v in chs.iter().flatten() {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn quant(c: &[f32], sc: f64, q: &mut [i32]) {
    for (d, &v) in q.iter_mut().zip(c) {
        *d = js::round(f64::from(v) * sc) as i32;
    }
}

/// The blob for a source's channels (each the same length), checked by decoding it again.
pub fn pack(chs: &[Vec<f32>]) -> Vec<u8> {
    let len = chs.first().map_or(0, Vec::len);
    let kind = kind_of(chs);
    if kind == 0 {
        return raw(chs);
    }
    let (sc, width) = (f64::from(1u32 << (kind - 1)), u32::from(kind) + 2);
    let mut d: [Vec<i32>; 5] = std::array::from_fn(|_| vec![0; BLOCK]);
    let mut q = vec![0i32; BLOCK];
    let mut w = Writer { out: Vec::with_capacity(64 + len * chs.len() * 2), ..Writer::default() };
    w.put(u64::from(kind), 8);
    for a in (0..len).step_by(BLOCK) {
        let n = BLOCK.min(len - a);
        for c in chs {
            quant(&c[a..a + n], sc, &mut q[..n]);
            encode_block(&mut w, &q[..n], width, &mut d);
        }
    }
    if w.bits > 0 {
        w.put(0, 8 - w.bits);
    }
    if w.out.len() > chs.len() * len * 4 || !verified(&w.out, chs, sc, width) {
        return raw(chs); // not smaller, or a codec bug: it can cost size, never sound
    }
    w.out
}

/// the blob decodes block by block to exactly the integers it was made from
fn verified(blob: &[u8], chs: &[Vec<f32>], sc: f64, width: u32) -> bool {
    let len = chs.first().map_or(0, Vec::len);
    let (mut q, mut v, mut r) = (vec![0i32; BLOCK], vec![0i32; BLOCK], vec![0i32; BLOCK]);
    let mut s = Reader { b: blob, i: 1, acc: 0, bits: 0 };
    for a in (0..len).step_by(BLOCK) {
        let n = BLOCK.min(len - a);
        for c in chs {
            quant(&c[a..a + n], sc, &mut q[..n]);
            if decode_block(&mut s, &mut v[..n], width, &mut r).is_err() || q[..n] != v[..n] {
                return false;
            }
        }
    }
    true
}

/// `n` zero samples, or an error when memory cannot hold them (a length read from a file: JS throws a RangeError)
pub(crate) fn zeros(n: usize) -> Result<Vec<f32>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::Format("소리가 너무 길어 메모리에 담을 수 없어요".into()))?;
    v.resize(n, 0.0);
    Ok(v)
}

/// The channels (each `length` frames) of a blob.
pub fn unpack(b: &[u8], channels: usize, length: usize) -> Result<Vec<Vec<f32>>> {
    match b.first() {
        Some(0) => {
            if b.len() != 1 + channels * length * 4 {
                return Err(bad());
            }
            // each channel read straight from its bytes (channels one after another)
            let ch = |c: &[u8]| c.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
            if length == 0 {
                return Ok(vec![vec![]; channels]); // chunks of no bytes do not exist
            }
            Ok(b[1..].chunks_exact(length * 4).map(ch).collect())
        }
        Some(&kind @ (16 | 24)) => unpack_bits(b, kind, channels, length),
        _ => Err(bad()),
    }
}

fn unpack_bits(b: &[u8], kind: u8, channels: usize, length: usize) -> Result<Vec<Vec<f32>>> {
    let (s, width) = (1.0 / f64::from(1u32 << (kind - 1)), u32::from(kind) + 2);
    let mut rd = Reader { b, i: 1, acc: 0, bits: 0 };
    let mut out = (0..channels).map(|_| zeros(length)).collect::<Result<Vec<_>>>()?;
    let (mut v, mut r) = (vec![0i32; BLOCK], vec![0i32; BLOCK]);
    for a in (0..length).step_by(BLOCK) {
        let n = BLOCK.min(length - a);
        for f in &mut out {
            decode_block(&mut rd, &mut v[..n], width, &mut r)?;
            for (d, &x) in f[a..a + n].iter_mut().zip(&v[..n]) {
                *d = (f64::from(x) * s) as f32;
            }
        }
    }
    if rd.i != b.len() || rd.bits >= 8 || rd.acc != 0 {
        return Err(bad()); // the whole stream, then only zero padding
    }
    Ok(out)
}
