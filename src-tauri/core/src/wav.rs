//! WAV export byte for byte as src/core/encoders.js encodeWav (16-bit with its seeded TPDF dither, 24-bit rounded),
//! and a reader for PCM 16/24-bit and float32 files (what Sori writes, plus the float format other tools write).
use crate::{js, Error, Result};

/// To 16 bits with TPDF dither (two uniform randoms one step wide), xorshift32 seeded per file so the same sound
/// gives the same bytes. Exact zeros stay 0 and do not advance the generator.
struct Dither(u32);

impl Dither {
    fn u(&mut self) -> f64 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.0 = s;
        f64::from(s) / 4294967296.0
    }
    fn q(&mut self, x: f32) -> i16 {
        if x == 0.0 {
            return 0;
        }
        let v = js::round(f64::from(x) * 32767.0 + self.u() - self.u()); // this order: float sums are not associative
        if v.is_nan() {
            0
        } else {
            v.clamp(-32768.0, 32767.0) as i16
        }
    }
}

/// The 44-byte header + interleaved samples; bits 16 or 24 (the two Sori exports), channels of equal length.
pub fn encode_wav(ch: &[Vec<f32>], sr: u32, bits: u16) -> Vec<u8> {
    assert!(bits == 16 || bits == 24, "WAV export is 16 or 24 bits");
    let (nch, n, bps) = (ch.len() as u32, ch.first().map_or(0, Vec::len), u32::from(bits / 8));
    let data = n as u32 * nch * bps;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 1 | (nch << 16), sr, sr * nch * bps, (nch * bps) | (u32::from(bits) << 16)] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    let mut d = Dither(0x9e3779b9);
    for i in 0..n {
        for c in ch {
            let x = c[i];
            if bits == 16 {
                out.extend_from_slice(&d.q(x).to_le_bytes());
                continue;
            }
            let s = if x.is_nan() { 0 } else { js::round(f64::from(x.clamp(-1.0, 1.0)) * 8388607.0) as i32 };
            out.extend_from_slice(&s.to_le_bytes()[..3]);
        }
    }
    out
}

/// A WAV file's sound: channels as f32 in [-1, 1) for integer PCM.
#[derive(Debug, Clone, PartialEq)]
pub struct Wav {
    pub sample_rate: u32,
    pub ch: Vec<Vec<f32>>,
}

fn bad() -> Error {
    Error::Format("WAV 파일을 읽을 수 없어요".into())
}
fn u16_at(b: &[u8], i: usize) -> Result<u16> {
    let b = b.get(i..i + 2).ok_or_else(bad)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
fn u32_at(b: &[u8], i: usize) -> Result<u32> {
    let b = b.get(i..i + 4).ok_or_else(bad)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

type Fmt = (u16, u16, u32, u16);
/// The "fmt " and "data" chunks: (format tag, channels, rate, bits) and the data bytes (cut to the file's end).
fn chunks(b: &[u8]) -> Result<(Fmt, &[u8])> {
    if b.get(0..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Err(bad());
    }
    let (mut fmt, mut at) = (None, 12);
    while at + 8 <= b.len() {
        let size = u32_at(b, at + 4)? as usize;
        let body = &b[at + 8..b.len().min(at + 8 + size)];
        match &b[at..at + 4] {
            b"fmt " => {
                let mut tag = u16_at(body, 0)?;
                if tag == 0xFFFE {
                    tag = u16_at(body, 24)?; // WAVE_FORMAT_EXTENSIBLE: the sub-format GUID starts with the tag
                }
                fmt = Some((tag, u16_at(body, 2)?, u32_at(body, 4)?, u16_at(body, 14)?));
            }
            b"data" => return Ok((fmt.ok_or_else(bad)?, body)),
            _ => {}
        }
        at += 8 + size + (size & 1); // chunks are padded to even sizes
    }
    Err(bad())
}

/// Reads PCM 16/24-bit and float32 WAV.
pub fn read_wav(b: &[u8]) -> Result<Wav> {
    let ((tag, nch, sample_rate, bits), data) = chunks(b)?;
    let sample: fn(&[u8]) -> f32 = match (tag, bits) {
        (1, 16) => |s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
        (1, 24) => |s| (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8388608.0,
        (3, 32) => |s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        _ => return Err(Error::Format("지원하지 않는 WAV 형식이에요 (16/24비트 PCM, 32비트 float만)".into())),
    };
    let (nch, step) = (usize::from(nch), usize::from(bits / 8));
    if nch == 0 {
        return Err(bad());
    }
    let frames = data.len() / (nch * step);
    let mut ch = vec![Vec::with_capacity(frames); nch];
    for f in data.chunks_exact(nch * step) {
        for (c, s) in ch.iter_mut().zip(f.chunks_exact(step)) {
            c.push(sample(s));
        }
    }
    Ok(Wav { sample_rate, ch })
}
