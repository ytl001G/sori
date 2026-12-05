//! fft.js 4.0.4 (Fedor Indutny, MIT; licenses/fft.js-MIT.txt) step for step: radix-4 over interleaved complex
//! doubles, the same operations in the same order, so a transform gives the bits the JS library gave (the noise
//! reduction's result must not change). The trig table comes from JS (Math.cos / Math.sin are V8's). The loops index
//! without bounds checks (a quarter of the noise reduction's time): the two public transforms check the lengths.
pub struct Fft {
    size: usize,
    csize: usize,
    table: Vec<f64>,
    width: u32,
    bitrev: Vec<usize>,
}

impl Fft {
    /// table: cos(pi i / size), -sin(pi i / size) for even i < 2 size, as fft.js builds it
    pub fn new(size: usize, table: Vec<f64>) -> Self {
        assert!(size.is_power_of_two() && size >= 4 && table.len() == 2 * size);
        let power = size.trailing_zeros();
        let width = if power.is_multiple_of(2) {
            power - 1
        } else {
            power
        };
        let bitrev = (0..1usize << width)
            .map(|j| {
                (0..width)
                    .step_by(2)
                    .fold(0, |r, shift| r | ((j >> shift) & 3) << (width - shift - 2))
            })
            .collect();
        Fft {
            size,
            csize: size << 1,
            table,
            width,
            bitrev,
        }
    }

    pub fn complete_spectrum(&self, s: &mut [f64]) {
        let size = self.csize;
        for i in (2..size >> 1).step_by(2) {
            s[size - i] = s[i];
            s[size - i + 1] = -s[i + 1];
        }
    }

    pub fn inverse(&self, out: &mut [f64], data: &[f64]) {
        assert!(out.len() == self.csize && data.len() == self.csize);
        // safety: every index is under csize, the table's under 2 size (fft.js's own index ranges)
        unsafe { self.transform4(out, data, -1.0) };
        let n = self.size as f64;
        for v in out.iter_mut() {
            *v /= n;
        }
    }

    unsafe fn transform4(&self, out: &mut [f64], data: &[f64], inv: f64) {
        let size = self.csize;
        let mut step = 1usize << self.width;
        let mut len = (size / step) << 1;
        for (t, off) in (0..size).step_by(len).enumerate() {
            if len == 4 {
                single2(out, data, off, self.bitrev[t], step);
            } else {
                single4(out, data, off, self.bitrev[t], step, inv);
            }
        }
        let table = &self.table;
        step >>= 2;
        while step >= 2 {
            len = (size / step) << 1;
            let q = len >> 2;
            for out_off in (0..size).step_by(len) {
                let (mut i, mut k) = (out_off, 0);
                while i < out_off + q {
                    let (a, b, c, d) = (i, i + q, i + 2 * q, i + 3 * q);
                    let (ar, ai, br, bi) = (
                        *out.get_unchecked(a),
                        *out.get_unchecked(a + 1),
                        *out.get_unchecked(b),
                        *out.get_unchecked(b + 1),
                    );
                    let (cr, ci, dr, di) = (
                        *out.get_unchecked(c),
                        *out.get_unchecked(c + 1),
                        *out.get_unchecked(d),
                        *out.get_unchecked(d + 1),
                    );
                    let (tbr, tbi) = (*table.get_unchecked(k), inv * *table.get_unchecked(k + 1));
                    let (mbr, mbi) = (br * tbr - bi * tbi, br * tbi + bi * tbr);
                    let (tcr, tci) = (
                        *table.get_unchecked(2 * k),
                        inv * *table.get_unchecked(2 * k + 1),
                    );
                    let (mcr, mci) = (cr * tcr - ci * tci, cr * tci + ci * tcr);
                    let (tdr, tdi) = (
                        *table.get_unchecked(3 * k),
                        inv * *table.get_unchecked(3 * k + 1),
                    );
                    let (mdr, mdi) = (dr * tdr - di * tdi, dr * tdi + di * tdr);
                    let (t0r, t0i, t1r, t1i) = (ar + mcr, ai + mci, ar - mcr, ai - mci);
                    let (t2r, t2i) = (mbr + mdr, mbi + mdi);
                    let (t3r, t3i) = (inv * (mbr - mdr), inv * (mbi - mdi));
                    *out.get_unchecked_mut(a) = t0r + t2r;
                    *out.get_unchecked_mut(a + 1) = t0i + t2i;
                    *out.get_unchecked_mut(b) = t1r + t3i;
                    *out.get_unchecked_mut(b + 1) = t1i - t3r;
                    *out.get_unchecked_mut(c) = t0r - t2r;
                    *out.get_unchecked_mut(c + 1) = t0i - t2i;
                    *out.get_unchecked_mut(d) = t1r - t3i;
                    *out.get_unchecked_mut(d + 1) = t1i + t3r;
                    i += 2;
                    k += step;
                }
            }
            step >>= 2;
        }
    }

    /// data: `size` real values; out: the first half of the spectrum and what fft.js leaves in the rest
    pub fn real(&self, out: &mut [f64], data: &[f64]) {
        assert!(out.len() == self.csize && data.len() == self.size);
        unsafe { self.real4(out, data) } // safety: as inverse
    }

    unsafe fn real4(&self, out: &mut [f64], data: &[f64]) {
        let (size, inv) = (self.csize, 1.0f64);
        let mut step = 1usize << self.width;
        let mut len = (size / step) << 1;
        for (t, off) in (0..size).step_by(len).enumerate() {
            if len == 4 {
                single_real2(out, data, off, self.bitrev[t] >> 1, step >> 1);
            } else {
                single_real4(out, data, off, self.bitrev[t] >> 1, step >> 1, inv);
            }
        }
        let table = &self.table;
        step >>= 2;
        while step >= 2 {
            len = (size / step) << 1;
            let (half, q) = (len >> 1, len >> 2);
            let hq = q >> 1;
            for out_off in (0..size).step_by(len) {
                let (mut i, mut k) = (0, 0);
                while i <= hq {
                    let a = out_off + i;
                    let (b, c, d) = (a + q, a + 2 * q, a + 3 * q);
                    let (ar, ai, br, bi) = (
                        *out.get_unchecked(a),
                        *out.get_unchecked(a + 1),
                        *out.get_unchecked(b),
                        *out.get_unchecked(b + 1),
                    );
                    let (cr, ci, dr, di) = (
                        *out.get_unchecked(c),
                        *out.get_unchecked(c + 1),
                        *out.get_unchecked(d),
                        *out.get_unchecked(d + 1),
                    );
                    let (tbr, tbi) = (*table.get_unchecked(k), inv * *table.get_unchecked(k + 1));
                    let (mbr, mbi) = (br * tbr - bi * tbi, br * tbi + bi * tbr);
                    let (tcr, tci) = (
                        *table.get_unchecked(2 * k),
                        inv * *table.get_unchecked(2 * k + 1),
                    );
                    let (mcr, mci) = (cr * tcr - ci * tci, cr * tci + ci * tcr);
                    let (tdr, tdi) = (
                        *table.get_unchecked(3 * k),
                        inv * *table.get_unchecked(3 * k + 1),
                    );
                    let (mdr, mdi) = (dr * tdr - di * tdi, dr * tdi + di * tdr);
                    let (t0r, t0i, t1r, t1i) = (ar + mcr, ai + mci, ar - mcr, ai - mci);
                    let (t2r, t2i) = (mbr + mdr, mbi + mdi);
                    let (t3r, t3i) = (inv * (mbr - mdr), inv * (mbi - mdi));
                    *out.get_unchecked_mut(a) = t0r + t2r;
                    *out.get_unchecked_mut(a + 1) = t0i + t2i;
                    *out.get_unchecked_mut(b) = t1r + t3i;
                    *out.get_unchecked_mut(b + 1) = t1i - t3r;
                    if i == 0 {
                        *out.get_unchecked_mut(c) = t0r - t2r;
                        *out.get_unchecked_mut(c + 1) = t0i - t2i;
                    } else if i != hq {
                        // the flipped half
                        let (st0r, st0i, st1r, st1i) = (t1r, -t1i, t0r, -t0i);
                        let (st2r, st2i, st3r, st3i) =
                            (-inv * t3i, -inv * t3r, -inv * t2i, -inv * t2r);
                        let (sa, sb) = (out_off + q - i, out_off + half - i);
                        *out.get_unchecked_mut(sa) = st0r + st2r;
                        *out.get_unchecked_mut(sa + 1) = st0i + st2i;
                        *out.get_unchecked_mut(sb) = st1r + st3i;
                        *out.get_unchecked_mut(sb + 1) = st1i - st3r;
                    }
                    i += 2;
                    k += step;
                }
            }
            step >>= 2;
        }
    }
}

unsafe fn single2(out: &mut [f64], data: &[f64], o: usize, off: usize, step: usize) {
    let (er, ei, or, oi) = (
        *data.get_unchecked(off),
        *data.get_unchecked(off + 1),
        *data.get_unchecked(off + step),
        *data.get_unchecked(off + step + 1),
    );
    *out.get_unchecked_mut(o) = er + or;
    *out.get_unchecked_mut(o + 1) = ei + oi;
    *out.get_unchecked_mut(o + 2) = er - or;
    *out.get_unchecked_mut(o + 3) = ei - oi;
}

unsafe fn single4(out: &mut [f64], data: &[f64], o: usize, off: usize, step: usize, inv: f64) {
    let (ar, ai, br, bi) = (
        *data.get_unchecked(off),
        *data.get_unchecked(off + 1),
        *data.get_unchecked(off + step),
        *data.get_unchecked(off + step + 1),
    );
    let (cr, ci) = (
        *data.get_unchecked(off + 2 * step),
        *data.get_unchecked(off + 2 * step + 1),
    );
    let (dr, di) = (
        *data.get_unchecked(off + 3 * step),
        *data.get_unchecked(off + 3 * step + 1),
    );
    let (t0r, t0i, t1r, t1i) = (ar + cr, ai + ci, ar - cr, ai - ci);
    let (t2r, t2i, t3r, t3i) = (br + dr, bi + di, inv * (br - dr), inv * (bi - di));
    *out.get_unchecked_mut(o) = t0r + t2r;
    *out.get_unchecked_mut(o + 1) = t0i + t2i;
    *out.get_unchecked_mut(o + 2) = t1r + t3i;
    *out.get_unchecked_mut(o + 3) = t1i - t3r;
    *out.get_unchecked_mut(o + 4) = t0r - t2r;
    *out.get_unchecked_mut(o + 5) = t0i - t2i;
    *out.get_unchecked_mut(o + 6) = t1r - t3i;
    *out.get_unchecked_mut(o + 7) = t1i + t3r;
}

unsafe fn single_real2(out: &mut [f64], data: &[f64], o: usize, off: usize, step: usize) {
    let (e, od) = (*data.get_unchecked(off), *data.get_unchecked(off + step));
    *out.get_unchecked_mut(o) = e + od;
    *out.get_unchecked_mut(o + 1) = 0.0;
    *out.get_unchecked_mut(o + 2) = e - od;
    *out.get_unchecked_mut(o + 3) = 0.0;
}

unsafe fn single_real4(out: &mut [f64], data: &[f64], o: usize, off: usize, step: usize, inv: f64) {
    let (ar, br, cr, dr) = (
        *data.get_unchecked(off),
        *data.get_unchecked(off + step),
        *data.get_unchecked(off + 2 * step),
        *data.get_unchecked(off + 3 * step),
    );
    let (t0r, t1r, t2r, t3r) = (ar + cr, ar - cr, br + dr, inv * (br - dr));
    *out.get_unchecked_mut(o) = t0r + t2r;
    *out.get_unchecked_mut(o + 1) = 0.0;
    *out.get_unchecked_mut(o + 2) = t1r;
    *out.get_unchecked_mut(o + 3) = -t3r;
    *out.get_unchecked_mut(o + 4) = t0r - t2r;
    *out.get_unchecked_mut(o + 5) = 0.0;
    *out.get_unchecked_mut(o + 6) = t1r;
    *out.get_unchecked_mut(o + 7) = t3r;
}
