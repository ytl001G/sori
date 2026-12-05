// Loudness (ITU-R BS.1770 / EBU R128): K-weighted, gated integrated loudness in LUFS, and an offline lookahead peak
// limiter. Used by 음량 맞추기 (voice.js). Pure, no DOM. A mono channel counts once, as the standard says: a centred
// mono track leaves the stereo panner at -3 dB per side, so its export measures the same.
const FX = require('./effects');
const WASM = require('./wasm');

// K-weighting: high shelf (+4 dB above ~1.7 kHz) then high pass (~38 Hz), for any sample rate
function kStages(sr) {
  const tq = (f0, q) => { const K = Math.tan(Math.PI * f0 / sr); return { K, q, a0: 1 + K / q + K * K }; };
  const s = tq(1681.974450955533, 0.7071752369554196), Vh = 10 ** (3.999843853973347 / 20);
  const Vb = Vh ** 0.4996667741545416, K2 = s.K * s.K;
  const shelf = [(Vh + Vb * s.K / s.q + K2) / s.a0, 2 * (K2 - Vh) / s.a0, (Vh - Vb * s.K / s.q + K2) / s.a0,
    2 * (K2 - 1) / s.a0, (1 - s.K / s.q + K2) / s.a0];
  const h = tq(38.13547087602444, 0.5003270373238773), H2 = h.K * h.K;
  return [shelf, [1, -2, 1, 2 * (H2 - 1) / h.a0, (1 - h.K / h.q + H2) / h.a0]];
}
const lufsOf = (z) => -0.691 + 10 * Math.log10(z);
// mean square of 400 ms blocks every 100 ms, summed over channels
function blocks(ch, sr) {
  const st = kStages(sr), B = Math.round(0.4 * sr), H = Math.round(0.1 * sr), n = ch[0].length, out = [];
  const count = n >= B ? Math.floor((n - B) / H) + 1 : 0;
  // the running sum of squares, kept only where a block starts (a) or ends (b): the sum at every sample was 8 bytes
  // a sample (1.4 GB a channel for an hour). Read from the filter a piece at a time: no filtered copy of the channel
  const pre = ch.map((c) => {
    const a = new Float64Array(count), b = new Float64Array(count);
    let p = 0, i = 0, ia = 0, ib = 0;
    FX.biquadSteps(c, st, (x, at) => { // x[j] is frame at + j; the sums in locals (a closure's own are slow to write)
      const end = at + x.length;
      let q = p, k = i;
      while (ib < count) { // block ia starts at ia * H, block ib ends at ib * H + B: whichever comes first
        const start = ia < count && ia * H <= ib * H + B, to = start ? ia * H : ib * H + B;
        for (let j = k - at, stop = Math.min(to, end) - at; j < stop; j++) q += x[j] * x[j];
        k = Math.max(k, Math.min(to, end));
        if (to > end) break;
        if (start) a[ia++] = q; else b[ib++] = q;
      }
      p = q; i = k;
    });
    return [a, b];
  });
  for (let k = 0; k < count; k++) out.push(pre.reduce((z, [a, b]) => z + (b[k] - a[k]) / B, 0));
  return out;
}
const mean = (a) => a.reduce((x, y) => x + y, 0) / a.length;
// integrated loudness: blocks above -70 LUFS, then above (their loudness - 10); -Infinity when nothing is left
// (silence, or shorter than one 400 ms block)
function integrated(ch, sr) {
  const z = blocks(ch, sr).filter((v) => lufsOf(v) > -70);
  if (!z.length) return -Infinity;
  const rel = lufsOf(mean(z)) - 10, g = z.filter((v) => lufsOf(v) > rel);
  return lufsOf(mean(g));
}

// True peak (as BS.1770 Annex 2, with a longer filter): the wave a player draws between samples can rise above every
// sample (a 12 kHz sine at 45 deg: +3 dB; bright noise limited to -1 dB by samples alone: +4.1 dBTP), so the limiters
// read it 4x: rows[p - 1] gives the point p/4 of the way from x[i] to x[i + 1] from x[i - TP_HALF + 1 .. i + TP_HALF]
// (Blackman-windowed sinc, unit gain). 64 taps: bright noise -0.67 dBTP after a -1 dB limit, 48: -0.38 (8x reference).
const TP_HALF = 32;
function tpTaps() {
  const T = TP_HALF, w = (t) => 0.42 + 0.5 * Math.cos(Math.PI * t / T) + 0.08 * Math.cos(2 * Math.PI * t / T);
  return [1, 2, 3].map((p) => {
    const row = Float32Array.from({ length: 2 * T }, (_, k) => {
      const t = k - T + 1 - p / 4;
      return (Math.sin(Math.PI * t) / (Math.PI * t)) * w(t);
    });
    const sum = row.reduce((a, b) => a + b, 0);
    return Float64Array.from(row, (v) => v / sum);
  });
}
const TAPS = tpTaps(), REACH = Math.max(...TAPS.map((r) => r.reduce((a, v) => a + Math.abs(v), 0)));
// per frame: the largest |x| from it up to the next frame (itself and the 3 points after it), over the channels.
// A point is at most REACH x the largest |x| it is read from: where that stays <= floor the filter is skipped (the
// frame's own |x| stands), exact for anything above floor; a limiter needs no more
function peaks(ch, floor = 0) {
  const n = ch[0].length, H = TP_HALF, B = 1 << 16, out = new Float32Array(n), m = WASM.get();
  // B frames at a time (memory stays small); the loop is Rust (src-tauri/wasm/src/tp.rs), the JS loop's bits
  WASM.withMem([Float64Array.from(TAPS.flatMap((r) => [...r])), new Float32Array(B + 2 * H), new Float32Array(B)],
    (taps, p, o) => {
      const view = (at, k) => new Float32Array(m.memory.buffer, at, k);
      for (const x of ch) {
        for (let s = 0; s < n; s += B) {
          const k = Math.min(B, n - s), w = k + 2 * H - 1, first = s - H + 1; // p[j] = x[first + j], zeros outside
          const from = Math.max(0, first), pv = view(p, w);
          pv.fill(0); pv.set(x.subarray(from, Math.min(n, first + w)), from - first);
          view(o, k).set(out.subarray(s, s + k));
          m.tp_peaks(p, k, taps, REACH, floor, o);
          out.set(view(o, k), s);
        }
      }
    });
  return out;
}
// Brickwall limiter with the rule of worklets.js Limiter (moving average of a trailing min-hold, 5 ms) but offline,
// so without delay: every averaged value covers the frame it lands on, so no frame and no point up to the next one
// (pk, true peak) goes above the ceiling. A 50 ms release follows; it only ever lowers the gain further. k: a gain
// first (the sound and its peaks times k, each stored as float32, as a scaled copy would be; no copy is made)
// the limiter's hold and average length in frames (5 ms; the live one in worklets.js and the latency in chain.js too)
const limWindow = (sr) => Math.max(2, Math.round(sr * 0.005));
function limit(ch, sr, ceilingDb = -1, pk = null, k = 1) {
  const n = ch[0].length, L = limWindow(sr), c = 10 ** (ceilingDb / 20);
  const y = ch.map(() => new Float32Array(n)), rel = 1 - Math.exp(-1 / (sr * 0.05)), m = WASM.get();
  const top = pk || peaks(ch, c / k);
  // the gain per frame is Rust (tp.rs), fed in steps: its gains come L - 1 frames behind the peaks
  WASM.withMem([new Float32Array(FX.STEP), new Float32Array(FX.STEP + L)], (pin, pout) => {
    const h = m.lim_new(L, c, rel);
    let made = 0;
    const take = (got) => {
      const g = new Float32Array(m.memory.buffer, pout, got);
      for (let j = 0; j < ch.length; j++) {
        const x = ch[j].subarray(made, made + got), out = y[j].subarray(made, made + got);
        for (let i = 0; i < got; i++) out[i] = Math.fround(x[i] * k) * g[i];
      }
      made += got;
    };
    for (let at = 0; at < n; at += FX.STEP) {
      const part = top.subarray(at, at + FX.STEP), v = new Float32Array(m.memory.buffer, pin, part.length);
      for (let i = 0; i < part.length; i++) v[i] = part[i] * k;
      take(m.lim_push(h, pin, part.length, pout));
    }
    take(m.lim_end(h, pout));
  });
  return y;
}

// to `target` LUFS, true peaks held at -1 dB; null when it cannot be measured. Limiting lowers the loudness a little,
// so the gain is corrected and the limiter run again (up to 4 times, within 0.1 LU). peaksOf: peaks, or the same
// elsewhere (a Promise of it: voice.js reads a long take's channels on other CPUs)
async function toLoudness(ch, sr, target, peaksOf = peaks) {
  const now = integrated(ch, sr);
  if (!Number.isFinite(now)) return null;
  let gainDb = target - now, y = null, pk = null, floor = Infinity;
  for (let pass = 0; pass < 4; pass++) {
    const k = 10 ** (gainDb / 20), f = 10 ** (-1 / 20) / k;
    // peaks scale with the gain: read once, exact down to half the ceiling's level (a later pass raises it a little)
    if (f < floor) pk = await peaksOf(ch, (floor = f / 2));
    y = null; // the last pass's result goes before the next is made (an hour of stereo: 1.4 GB)
    y = limit(ch, sr, -1, pk, k);
    const off = target - integrated(y, sr);
    if (Math.abs(off) < 0.1) break;
    gainDb += off;
  }
  return y;
}

module.exports = { integrated, limit, limWindow, toLoudness, peaks, tpTaps, TP_HALF };
