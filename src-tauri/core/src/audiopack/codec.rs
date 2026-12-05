//! The bit coding of a packed blob: fixed-predictor residuals, Rice-coded, read back exactly as the JS reads.
use crate::{Error, Result};

pub(super) const BLOCK: usize = 4096;
const PART: usize = 512;
const ESC: u32 = 24;

pub(super) fn bad() -> Error {
    Error::Format("소리 데이터가 손상됐어요".into())
}
const fn mask(bits: u32) -> u64 {
    (1u64 << bits) - 1
}
/// zigzag of a residual, wrapping like the JS int32 ops
fn zig(r: i32) -> u32 {
    (r.wrapping_shl(1) ^ (r >> 31)) as u32
}

// ---- bit writer ----
#[derive(Default)]
pub(super) struct Writer {
    pub(super) out: Vec<u8>,
    pub(super) acc: u64,
    pub(super) bits: u32,
}

impl Writer {
    pub(super) fn put(&mut self, v: u64, k: u32) {
        self.acc = (self.acc << k) | v;
        self.bits += k;
        while self.bits >= 8 {
            self.bits -= 8;
            self.out.push((self.acc >> self.bits) as u8);
        }
        self.acc &= mask(self.bits);
    }
    /// v >= 0, 12 < k <= 36
    fn put_wide(&mut self, v: u64, k: u32) {
        self.put(v / 4096, k - 12);
        self.put(v % 4096, 12);
    }
}

/// residuals of every order of x into d[o] (valid from index o); returns the order with the smallest sum
fn differences(x: &[i32], d: &mut [Vec<i32>; 5]) -> usize {
    let (mut s, mut p) = ([0i64; 5], [0i32; 4]);
    for (j, &e0) in x.iter().enumerate() {
        let e = [e0, e0 - p[0], e0 - p[0] - p[1], e0 - p[0] - p[1] - p[2], e0 - p[0] - p[1] - p[2] - p[3]];
        for o in 0..5 {
            d[o][j] = e[o];
            if j >= 4 {
                s[o] += i64::from(e[o]).abs();
            }
        }
        p.copy_from_slice(&e[..4]);
    }
    let mut o = 0;
    for k in 1..=4.min(x.len().saturating_sub(1)) {
        if s[k] < s[o] {
            o = k;
        }
    }
    o
}

/// one block of one channel: order, warm-up samples (offset binary, `width` bits), Rice-coded partitions
pub(super) fn encode_block(w: &mut Writer, x: &[i32], width: u32, d: &mut [Vec<i32>; 5]) {
    let n = x.len();
    let o = differences(x, d);
    let (r, off) = (&d[o], 1i64 << (width - 1));
    w.put(o as u64, 3);
    for &v in &x[..o] {
        w.put_wide((i64::from(v) + off) as u64, width);
    }
    let mut p = o;
    while p < n {
        let end = n.min((p / PART + 1) * PART);
        let sum: i64 = r[p..end].iter().map(|&v| i64::from(zig(v))).sum();
        let mut k = 0u32;
        while k < 24 && ((end - p) as i64) << (k + 1) < sum {
            k += 1;
        }
        w.put(u64::from(k), 5);
        for &v in &r[p..end] {
            let u = zig(v);
            let q = u >> k;
            if q >= ESC {
                w.put(mask(ESC), ESC); // escape: ESC ones, then u in 32 bits
                w.put_wide(u64::from(u), 32);
                continue;
            }
            w.put(mask(q + 1) - 1, q + 1); // q ones, a zero
            if k > 0 {
                w.put(u64::from(u) & mask(k), k);
            }
        }
        p = end;
    }
}

// ---- bit reader, refilled like the JS one (the end-of-stream check depends on it) ----
pub(super) struct Reader<'a> {
    pub(super) b: &'a [u8],
    pub(super) i: usize,
    pub(super) acc: u64,
    pub(super) bits: u32,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<()> {
        let v = *self.b.get(self.i).ok_or_else(bad)?;
        self.acc = (self.acc << 8) | u64::from(v);
        self.i += 1;
        self.bits += 8;
        Ok(())
    }
    fn get(&mut self, k: u32) -> Result<u64> {
        while self.bits < k {
            self.byte()?;
        }
        self.bits -= k;
        let v = (self.acc >> self.bits) & mask(k);
        self.acc &= mask(self.bits);
        Ok(v)
    }
    fn get_wide(&mut self, k: u32) -> Result<u64> {
        Ok(self.get(k - 12)? * 4096 + self.get(12)?)
    }
    /// unary: ones before a zero, or ESC ones; refilled up to 31 bits at a time
    fn unary(&mut self) -> Result<u32> {
        let mut q = 0;
        loop {
            while self.bits <= 23 && self.i < self.b.len() {
                self.byte()?;
            }
            if self.bits == 0 {
                return Err(bad());
            }
            let inv = !(self.acc as u32) & mask(self.bits) as u32;
            let ones = if inv != 0 { inv.leading_zeros() - (32 - self.bits) } else { self.bits };
            let take = ones.min(ESC - q);
            q += take;
            if q == ESC {
                self.bits -= take;
                self.acc &= mask(self.bits);
                return Ok(q);
            }
            if take < self.bits {
                self.bits -= take + 1;
                self.acc &= mask(self.bits);
                return Ok(q);
            }
            self.bits = 0;
            self.acc = 0;
        }
    }
    /// Rice residuals into r
    fn rice(&mut self, r: &mut [i32], k: u32) -> Result<()> {
        for v in r {
            let q = self.unary()?;
            let u = if q == ESC {
                self.get_wide(32)? as u32
            } else if k > 0 {
                ((u64::from(q) << k) | self.get(k)?) as u32
            } else {
                q
            };
            *v = ((u >> 1) as i32) ^ -((u & 1) as i32);
        }
        Ok(())
    }
}

/// one block of one channel into x (its length = the block's frames); r: scratch residuals
pub(super) fn decode_block(s: &mut Reader, x: &mut [i32], width: u32, r: &mut [i32]) -> Result<()> {
    let n = x.len();
    let o = s.get(3)? as usize;
    if o > 4 || o > n {
        return Err(bad());
    }
    let off = 1i64 << (width - 1);
    for v in &mut x[..o] {
        *v = (s.get_wide(width)? as i64 - off) as i32;
    }
    let mut p = o;
    while p < n {
        let end = n.min((p / PART + 1) * PART);
        let k = s.get(5)? as u32;
        if k > 24 {
            return Err(bad());
        }
        s.rice(&mut r[p..end], k)?;
        p = end;
    }
    // undo the o-th difference; JS stores exact sums into an Int32Array: they wrap
    let c: [i64; 4] = [[1, 0, 0, 0], [2, -1, 0, 0], [3, -3, 1, 0], [4, -6, 4, -1]][o.max(1) - 1];
    for i in o..n {
        let past: i64 = (0..o).map(|m| c[m] * i64::from(x[i - 1 - m])).sum();
        x[i] = (i64::from(r[i]) + past) as i32;
    }
    Ok(())
}
