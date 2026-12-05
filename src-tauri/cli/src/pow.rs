//! `10 ** (db / 20)` with the same bits as Node: V8's Math.pow is fdlibm's e_pow.c (deps/v8/src/base/ieee754.cc),
//! not the C library's (which differs in the last bit for 61 of the 731 volumes from -60.5 to 12.5 dB in 0.1 steps).
//! Only the path for a positive normal x, |y| < 2^31 and a normal result is ported: dB gains never leave it.
//! ====================================================
//! Copyright (C) 2004 by Sun Microsystems, Inc. All rights reserved.
//! Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is
//! preserved.
//! ====================================================
// fdlibm's constants as written there (each is the same double)
#![allow(clippy::excessive_precision, clippy::unreadable_literal)]

const BP: [f64; 2] = [1.0, 1.5];
const DP_H: [f64; 2] = [0.0, 5.84962487220764160156e-01];
const DP_L: [f64; 2] = [0.0, 1.35003920212974897128e-08];
const L: [f64; 6] = [
    5.99999999999994648725e-01,
    4.28571428578550184252e-01,
    3.33333329818377432918e-01,
    2.72728123808534006489e-01,
    2.30660745775561754067e-01,
    2.06975017800338417784e-01,
];
const P: [f64; 5] = [
    1.66666666666666019037e-01,
    -2.77777777770155933842e-03,
    6.61375632143793436117e-05,
    -1.65339022054652515390e-06,
    4.13813679705723846039e-08,
];
const LG2: f64 = std::f64::consts::LN_2; // fdlibm lg2 = 0x3FE62E42FEFA39EF, the same double
const LG2_H: f64 = 6.93147182464599609375e-01;
const LG2_L: f64 = -1.90465429995776804525e-09;
const CP: f64 = 9.61796693925975554329e-01;
const CP_H: f64 = 9.61796700954437255859e-01;
const CP_L: f64 = -7.02846165095275826516e-09;

fn hi(x: f64) -> i32 {
    (x.to_bits() >> 32) as i32
}
fn with_hi(x: f64, h: i32) -> f64 {
    f64::from_bits((u64::from(h as u32) << 32) | (x.to_bits() & 0xffff_ffff))
}
fn no_lo(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000)
}

/// log2(x) = t1 + t2 for a positive normal x, t1 with its low word cleared
fn log2_parts(x: f64) -> (f64, f64) {
    let ix0 = hi(x);
    let mut n = (ix0 >> 20) - 0x3ff;
    let j = ix0 & 0x000f_ffff;
    let mut ix = j | 0x3ff0_0000;
    let k = if j <= 0x3988E {
        0
    } else if j < 0xBB67A {
        1
    } else {
        n += 1;
        ix -= 0x0010_0000;
        0
    };
    let ax = with_hi(x, ix);
    let (u, v) = (ax - BP[k], 1.0 / (ax + BP[k]));
    let ss = u * v;
    let s_h = no_lo(ss);
    let t_h = f64::from_bits(u64::from((((ix >> 1) | 0x2000_0000) + 0x0008_0000 + ((k as i32) << 18)) as u32) << 32);
    let t_l = ax - (t_h - BP[k]);
    let s_l = v * ((u - s_h * t_h) - s_h * t_l);
    let s2 = ss * ss;
    let mut r = s2 * s2 * (L[0] + s2 * (L[1] + s2 * (L[2] + s2 * (L[3] + s2 * (L[4] + s2 * L[5])))));
    r += s_l * (s_h + ss);
    let s2 = s_h * s_h;
    let t_h = no_lo(3.0 + s2 + r);
    let t_l = r - ((t_h - 3.0) - s2);
    let (u, v) = (s_h * t_h, s_l * t_h + t_l * ss);
    let p_h = no_lo(u + v);
    let p_l = v - (p_h - u);
    let (z_h, z_l) = (CP_H * p_h, CP_L * p_h + p_l * CP + DP_L[k]);
    let t = f64::from(n);
    let t1 = no_lo(((z_h + z_l) + DP_H[k]) + t);
    (t1, z_l - (((t1 - t) - DP_H[k]) - z_h))
}

/// 2^(p_h + p_l) for |p_h + p_l| well inside the normal range
fn exp2_parts(mut p_h: f64, p_l: f64) -> f64 {
    let j = hi(p_l + p_h);
    let i = j & 0x7fff_ffff;
    let mut n = 0;
    if i > 0x3fe0_0000 {
        n = j + (0x0010_0000 >> (((i >> 20) - 0x3ff) + 1));
        let k = ((n & 0x7fff_ffff) >> 20) - 0x3ff;
        p_h -= f64::from_bits(u64::from((n & !(0x000f_ffff >> k)) as u32) << 32);
        n = ((n & 0x000f_ffff) | 0x0010_0000) >> (20 - k);
        if j < 0 {
            n = -n;
        }
    }
    let t = no_lo(p_l + p_h);
    let (u, v) = (t * LG2_H, (p_l - (t - p_h)) * LG2 + t * LG2_L);
    let z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (P[0] + t * (P[1] + t * (P[2] + t * (P[3] + t * P[4]))));
    let r = (z * t1) / ((t1 - 2.0) - (w + z * w));
    let z = 1.0 - (r - z);
    with_hi(z, hi(z).wrapping_add(((n as u32) << 20) as i32))
}

/// Math.pow(x, y) for a positive normal x and a moderate y (a dB gain)
pub fn pow(x: f64, y: f64) -> f64 {
    debug_assert!(x.is_normal() && x > 0.0 && y.abs() < 1000.0);
    // fdlibm's special values of y (-20 dB is y = -1, 10 dB is y = 0.5)
    match y {
        0.0 => return 1.0,
        1.0 => return x,
        -1.0 => return 1.0 / x,
        2.0 => return x * x,
        0.5 => return x.sqrt(),
        _ => {}
    }
    let (t1, t2) = log2_parts(x);
    let y1 = no_lo(y);
    exp2_parts(y1 * t1, (y - y1) * t1 + y * t2)
}

/// a dB value as a gain: 10 ** (db / 20)
pub fn gain(db: f64) -> f64 {
    pow(10.0, db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// gains are saved and printed at full precision, and dB rounded from Math.log10: both must give Node's bits
    #[test]
    fn gains_and_db_match_node() -> Result<(), Box<dyn std::error::Error>> {
        let js = "const r=[];for(let i=-6050;i<=1250;i++){const v=i/100,g=10**(v/20);\
            r.push([v,g,Math.round(20*Math.log10(g)*1e4)/1e4]);}console.log(JSON.stringify(r))";
        let Ok(o) = std::process::Command::new("node").args(["-e", js]).output() else {
            eprintln!("node not found: gains not checked against it");
            return Ok(());
        };
        let rows: Vec<Value> = serde_json::from_slice(&o.stdout)?;
        assert_eq!(rows.len(), 7301);
        for r in rows {
            let (Some(v), Some(g)) = (r[0].as_f64(), r[1].as_f64()) else {
                return Err(format!("not numbers: {r}").into());
            };
            assert_eq!(gain(v).to_bits(), g.to_bits(), "10 ** ({v} / 20)");
            assert_eq!(crate::summary::db(g).as_f64(), r[2].as_f64(), "dB of {g}");
        }
        Ok(())
    }
}
