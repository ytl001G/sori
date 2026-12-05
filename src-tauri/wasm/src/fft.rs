//! fft.js 4.0.4 (Fedor Indutny, MIT; licenses/fft.js-MIT.txt) step for step: radix-4 over interleaved complex
//! doubles, the same operations in the same order, so a transform gives the bits the JS library gave (the noise
//! reduction's result must not change). The trig table comes from JS (Math.cos / Math.sin are V8's).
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
        self.transform4(out, data, -1.0);
        let n = self.size as f64;
        for v in out.iter_mut() {
            *v /= n;
        }
    }

    fn transform4(&self, out: &mut [f64], data: &[f64], inv: f64) {
        let size = self.csize;
        let mut step = 1usize << self.width;
        let mut len = (size / step) << 1;
        for (o, &off) in out.chunks_exact_mut(len).zip(&self.bitrev) {
            if len == 4 {
                single2(o, data, off, step);
            } else {
                single4(o, data, off, step, inv);
            }
        }
        // the table as (cos, -sin) pairs: table[k] is pair k / 2 (k is a multiple of step, so even)
        let tp = self.table.as_chunks::<2>().0;
        step >>= 2;
        while step >= 2 {
            len = (size / step) << 1;
            let q = len >> 2;
            for block in out.chunks_exact_mut(len) {
                // the four quarters of the block, as (re, im) pairs: the butterfly's a, b, c and d
                let (ab, cd) = block.split_at_mut(2 * q);
                let ((qa, qb), (qc, qd)) = (ab.split_at_mut(q), cd.split_at_mut(q));
                let (qa, qb) = (qa.as_chunks_mut::<2>().0, qb.as_chunks_mut::<2>().0);
                let (qc, qd) = (qc.as_chunks_mut::<2>().0, qd.as_chunks_mut::<2>().0);
                let quads = qa
                    .iter_mut()
                    .zip(qb.iter_mut())
                    .zip(qc.iter_mut().zip(qd.iter_mut()));
                for (k, ((a, b), (c, d))) in (0..).step_by(step).zip(quads) {
                    let ([ar, ai], [br, bi], [cr, ci], [dr, di]) = (*a, *b, *c, *d);
                    let ([tbr, tbi], [tcr, tci], [tdr, tdi]) = (tp[k / 2], tp[k], tp[3 * k / 2]);
                    let (tbi, tci, tdi) = (inv * tbi, inv * tci, inv * tdi);
                    let (mbr, mbi) = (br * tbr - bi * tbi, br * tbi + bi * tbr);
                    let (mcr, mci) = (cr * tcr - ci * tci, cr * tci + ci * tcr);
                    let (mdr, mdi) = (dr * tdr - di * tdi, dr * tdi + di * tdr);
                    let (t0r, t0i, t1r, t1i) = (ar + mcr, ai + mci, ar - mcr, ai - mci);
                    let (t2r, t2i) = (mbr + mdr, mbi + mdi);
                    let (t3r, t3i) = (inv * (mbr - mdr), inv * (mbi - mdi));
                    *a = [t0r + t2r, t0i + t2i];
                    *b = [t1r + t3i, t1i - t3r];
                    *c = [t0r - t2r, t0i - t2i];
                    *d = [t1r - t3i, t1i + t3r];
                }
            }
            step >>= 2;
        }
    }

    /// data: `size` real values; out: the first half of the spectrum and what fft.js leaves in the rest
    pub fn real(&self, out: &mut [f64], data: &[f64]) {
        assert!(out.len() == self.csize && data.len() == self.size);
        let (size, inv) = (self.csize, 1.0f64);
        let mut step = 1usize << self.width;
        let mut len = (size / step) << 1;
        for (o, &off) in out.chunks_exact_mut(len).zip(&self.bitrev) {
            if len == 4 {
                single_real2(o, data, off >> 1, step >> 1);
            } else {
                single_real4(o, data, off >> 1, step >> 1, inv);
            }
        }
        let tp = self.table.as_chunks::<2>().0; // as in transform4
        step >>= 2;
        while step >= 2 {
            len = (size / step) << 1;
            let q = len >> 2;
            let (p, hq) = (q >> 1, q >> 1); // pairs in a quarter; fft.js's i runs to hq (i = 2 j)
            for block in out.chunks_exact_mut(len) {
                let (ab, cd) = block.split_at_mut(2 * q);
                let ((qa, qb), (qc, qd)) = (ab.split_at_mut(q), cd.split_at_mut(q));
                let (qa, qb) = (qa.as_chunks_mut::<2>().0, qb.as_chunks_mut::<2>().0);
                let (qc, qd) = (qc.as_chunks_mut::<2>().0, qd.as_chunks_mut::<2>().0);
                for j in 0..=hq / 2 {
                    let k = j * step;
                    let ([ar, ai], [br, bi], [cr, ci], [dr, di]) = (qa[j], qb[j], qc[j], qd[j]);
                    let ([tbr, tbi], [tcr, tci], [tdr, tdi]) = (tp[k / 2], tp[k], tp[3 * k / 2]);
                    let (tbi, tci, tdi) = (inv * tbi, inv * tci, inv * tdi);
                    let (mbr, mbi) = (br * tbr - bi * tbi, br * tbi + bi * tbr);
                    let (mcr, mci) = (cr * tcr - ci * tci, cr * tci + ci * tcr);
                    let (mdr, mdi) = (dr * tdr - di * tdi, dr * tdi + di * tdr);
                    let (t0r, t0i, t1r, t1i) = (ar + mcr, ai + mci, ar - mcr, ai - mci);
                    let (t2r, t2i) = (mbr + mdr, mbi + mdi);
                    let (t3r, t3i) = (inv * (mbr - mdr), inv * (mbi - mdi));
                    qa[j] = [t0r + t2r, t0i + t2i];
                    qb[j] = [t1r + t3i, t1i - t3r];
                    if j == 0 {
                        qc[j] = [t0r - t2r, t0i - t2i];
                    } else if 2 * j != hq {
                        // the flipped half: fft.js's out_off + q - i and out_off + half - i
                        let (st0r, st0i, st1r, st1i) = (t1r, -t1i, t0r, -t0i);
                        let (st2r, st2i, st3r, st3i) =
                            (-inv * t3i, -inv * t3r, -inv * t2i, -inv * t2r);
                        qa[p - j] = [st0r + st2r, st0i + st2i];
                        qb[p - j] = [st1r + st3i, st1i - st3r];
                    }
                }
            }
            step >>= 2;
        }
    }
}

// the first pass: `o` is one block of 4 or 8 values (chunks_exact), read from `data` at bit-reversed offsets
fn single2(o: &mut [f64], data: &[f64], off: usize, step: usize) {
    let [o0, o1, o2, o3] = o else { return };
    let (er, ei, or, oi) = (
        data[off],
        data[off + 1],
        data[off + step],
        data[off + step + 1],
    );
    (*o0, *o1, *o2, *o3) = (er + or, ei + oi, er - or, ei - oi);
}

fn single4(o: &mut [f64], data: &[f64], off: usize, step: usize, inv: f64) {
    let [o0, o1, o2, o3, o4, o5, o6, o7] = o else {
        return;
    };
    let (ar, ai, br, bi) = (
        data[off],
        data[off + 1],
        data[off + step],
        data[off + step + 1],
    );
    let (cr, ci) = (data[off + 2 * step], data[off + 2 * step + 1]);
    let (dr, di) = (data[off + 3 * step], data[off + 3 * step + 1]);
    let (t0r, t0i, t1r, t1i) = (ar + cr, ai + ci, ar - cr, ai - ci);
    let (t2r, t2i, t3r, t3i) = (br + dr, bi + di, inv * (br - dr), inv * (bi - di));
    (*o0, *o1, *o2, *o3) = (t0r + t2r, t0i + t2i, t1r + t3i, t1i - t3r);
    (*o4, *o5, *o6, *o7) = (t0r - t2r, t0i - t2i, t1r - t3i, t1i + t3r);
}

fn single_real2(o: &mut [f64], data: &[f64], off: usize, step: usize) {
    let [o0, o1, o2, o3] = o else { return };
    let (e, od) = (data[off], data[off + step]);
    (*o0, *o1, *o2, *o3) = (e + od, 0.0, e - od, 0.0);
}

fn single_real4(o: &mut [f64], data: &[f64], off: usize, step: usize, inv: f64) {
    let [o0, o1, o2, o3, o4, o5, o6, o7] = o else {
        return;
    };
    let (ar, br, cr, dr) = (
        data[off],
        data[off + step],
        data[off + 2 * step],
        data[off + 3 * step],
    );
    let (t0r, t1r, t2r, t3r) = (ar + cr, ar - cr, br + dr, inv * (br - dr));
    (*o0, *o1, *o2, *o3) = (t0r + t2r, 0.0, t1r, -t3r);
    (*o4, *o5, *o6, *o7) = (t0r - t2r, 0.0, t1r, t3r);
}
