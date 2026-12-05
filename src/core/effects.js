// Pure DSP effects: fx(ch: Float32Array[], sr, params) -> Float32Array[] (new arrays, input untouched).
// No DOM / AudioContext here so `npm test` runs them in Node.

const WASM = require('./wasm');

const STEP = 1 << 18; // samples per call into the WebAssembly module (a multiple of the noise reduction's hop)

const dbToLin = (db) => Math.pow(10, db / 20);
const copy = (ch) => ch.map((c) => c.slice());
const map = (ch, f) => ch.map((c) => {
  const o = new Float32Array(c.length);
  for (let i = 0; i < c.length; i++) o[i] = f(c[i], i, c.length);
  return o;
});

function peak(ch) {
  let p = 0;
  for (const c of ch) for (let i = 0; i < c.length; i++) { const v = Math.abs(c[i]); if (v > p) p = v; }
  return p;
}

const gain = (ch, sr, { db }) => { const g = dbToLin(db); return map(ch, (v) => v * g); };
function normalize(ch, sr, { db = -1 }) {
  const p = peak(ch);
  if (!p) return copy(ch);
  const g = dbToLin(db) / p;
  return map(ch, (v) => v * g);
}
const { fadeGain } = require('./edit');
const fadeIn = (ch, _sr, p = {}) => map(ch, (v, i, n) => v * (n > 1 ? fadeGain(p.shape, i / (n - 1)) : 1));
const fadeOut = (ch, _sr, p = {}) => map(ch, (v, i, n) => v * (n > 1 ? 1 - fadeGain(p.shape, i / (n - 1)) : 1));
const silence = (ch) => ch.map((c) => new Float32Array(c.length));
const reverse = (ch) => ch.map((c) => c.slice().reverse());

// ---- tempo / pitch (soundtouch) ----
function soundtouch(ch, sr, configure, outLen) {
  // soundtouchjs (LGPL) stays its own file: build/lgpl/soundtouch.js (global SoundTouchLib) where there is no Node
  const { SoundTouch, SimpleFilter } = globalThis.SoundTouchLib || require('soundtouchjs');
  const st = new SoundTouch();
  st.stretch.setParameters(sr, 0, 0, 8); // auto sequence/seek windows for the real rate
  configure(st);
  const L = ch[0], R = ch[1] || ch[0], n = L.length, pad = Math.round(sr * 0.5);
  // padding with silence lets the pipe flush its tail; output is cut to outLen
  const source = {
    extract(t, frames, pos) {
      let k = 0;
      for (; k < frames && pos + k < n + pad; k++) {
        const p = pos + k;
        t[2 * k] = p < n ? L[p] : 0;
        t[2 * k + 1] = p < n ? R[p] : 0;
      }
      return k;
    },
  };
  const filter = new SimpleFilter(source, st);
  const oL = new Float32Array(outLen), oR = new Float32Array(outLen), buf = new Float32Array(8192);
  let w = 0;
  while (w < outLen) {
    const got = filter.extract(buf, 4096);
    if (!got) break;
    for (let i = 0; i < got && w < outLen; i++, w++) { oL[w] = buf[2 * i]; oR[w] = buf[2 * i + 1]; }
  }
  return ch.length > 1 ? [oL, oR] : [oL];
}
const tempo = (ch, sr, { percent }) => soundtouch(ch, sr, (st) => { st.tempo = percent / 100; },
  Math.max(1, Math.round(ch[0].length * 100 / percent)));
const pitch = (ch, sr, { semitones }) => soundtouch(ch, sr, (st) => { st.pitchSemitones = semitones; }, ch[0].length);

// ---- biquad EQ (RBJ cookbook) ----
// [b0, b1, b2, a0, a1, a2] per filter type
const BIQUAD = {
  highpass: ({ cs, al }) => [(1 + cs) / 2, -(1 + cs), (1 + cs) / 2, 1 + al, -2 * cs, 1 - al],
  lowpass: ({ cs, al }) => [(1 - cs) / 2, 1 - cs, (1 - cs) / 2, 1 + al, -2 * cs, 1 - al],
  notch: ({ cs, al }) => [1, -2 * cs, 1, 1 + al, -2 * cs, 1 - al],
  peaking: ({ cs, al, A }) => [1 + al * A, -2 * cs, 1 - al * A, 1 + al / A, -2 * cs, 1 - al / A],
  lowshelf: ({ cs, A, sA }) => [
    A * ((A + 1) - (A - 1) * cs + sA), 2 * A * ((A - 1) - (A + 1) * cs), A * ((A + 1) - (A - 1) * cs - sA),
    (A + 1) + (A - 1) * cs + sA, -2 * ((A - 1) + (A + 1) * cs), (A + 1) + (A - 1) * cs - sA,
  ],
  highshelf: ({ cs, A, sA }) => [
    A * ((A + 1) + (A - 1) * cs + sA), -2 * A * ((A - 1) + (A + 1) * cs), A * ((A + 1) + (A - 1) * cs - sA),
    (A + 1) - (A - 1) * cs + sA, 2 * ((A - 1) - (A + 1) * cs), (A + 1) - (A - 1) * cs - sA,
  ],
};
function biquad(type, f0, sr, { db = 0, q = 0.707 } = {}) {
  const A = Math.pow(10, db / 40), w = 2 * Math.PI * Math.min(f0, sr * 0.49) / sr;
  const cs = Math.cos(w), al = Math.sin(w) / (2 * q), sA = 2 * Math.sqrt(A) * al;
  const [b0, b1, b2, a0, a1, a2] = BIQUAD[type]({ cs, al, A, sA });
  return [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
}
// filters in series over one channel: the loop is Rust (src-tauri/wasm/src/bq.rs), the same bits as the JS loop
// it replaced (double filter memory, each stage's output stored as float32). f(part, at): each filtered piece in
// turn (a view into the module's memory, valid during the call), so a reader needs no copy of the whole channel
function biquadSteps(x, stages, f) {
  const m = WASM.get(), k = stages.length;
  const mem = [Float64Array.from(stages.flat()), new Float64Array(4 * k), new Float32Array(Math.min(STEP, x.length))];
  WASM.withMem(mem, (co, st, buf) => {
    for (let at = 0; at < x.length; at += STEP) {
      const part = x.subarray(at, at + STEP);
      new Float32Array(m.memory.buffer, buf, part.length).set(part);
      m.bq_run(buf, part.length, co, k, st);
      f(new Float32Array(m.memory.buffer, buf, part.length), at);
    }
  });
}
function runBiquads(x, stages) {
  const y = new Float32Array(x.length);
  biquadSteps(x, stages, (part, at) => y.set(part, at));
  return y;
}
// coefficient list for the EQ; also used by the EQ graph to draw the response
function eqStages(sr, {
  lowcut = 0, low = 0, lowFreq = 120, mid = 0, midFreq = 1000, midQ = 0.9, high = 0, highFreq = 8000, highcut = 0,
}) {
  const stages = [];
  if (lowcut > 0) stages.push(biquad('highpass', lowcut, sr));
  if (low) stages.push(biquad('lowshelf', lowFreq, sr, { db: low }));
  if (mid) stages.push(biquad('peaking', midFreq, sr, { db: mid, q: midQ }));
  if (high) stages.push(biquad('highshelf', highFreq, sr, { db: high }));
  if (highcut > 0 && highcut < 20000 && highcut < sr / 2) stages.push(biquad('lowpass', highcut, sr));
  return stages;
}
function eq(ch, sr, params) {
  const stages = eqStages(sr, params);
  return ch.map((c) => runBiquads(c, stages));
}
// |H| of one biquad at angular frequency w
function biquadMag([b0, b1, b2, a1, a2], w) {
  const c1 = Math.cos(w), s1 = Math.sin(w), c2 = Math.cos(2 * w), s2 = Math.sin(2 * w);
  const nr = b0 + b1 * c1 + b2 * c2, ni = -(b1 * s1 + b2 * s2), dr = 1 + a1 * c1 + a2 * c2, di = -(a1 * s1 + a2 * s2);
  return Math.sqrt((nr * nr + ni * ni) / (dr * dr + di * di));
}

// ---- compressor: stereo-linked, dB-domain gain smoothing, no lookahead (no shift) ----
// the loop is Rust (src-tauri/wasm/src/cp.rs); fed in steps, the smoothed gain carried between them
function compressor(ch, sr, { threshold = -18, ratio = 4, attack = 10, release = 120, makeup = 0, knee = 6 }) {
  const m = WASM.get(), n = ch[0].length, out = ch.map(() => new Float32Array(n));
  const step = Math.max(1, Math.min(STEP, n));
  const ca = Math.exp(-1 / (sr * attack / 1000)), cr = Math.exp(-1 / (sr * release / 1000));
  const p = Float64Array.of(threshold, ratio, knee, makeup, ca, cr);
  const mem = [new Float32Array(ch.length * step), p, new Float64Array(1)];
  WASM.withMem(mem, (buf, pp, env) => {
    for (let at = 0; at < n; at += STEP) {
      const k = Math.min(STEP, n - at);
      ch.forEach((c, j) => new Float32Array(m.memory.buffer, buf + 4 * j * k, k).set(c.subarray(at, at + k)));
      m.cp_run(buf, k, ch.length, pp, env);
      out.forEach((o, j) => o.set(new Float32Array(m.memory.buffer, buf + 4 * j * k, k), at));
    }
  });
  return out;
}

// cut trailing near-silence but never below minLen (reverb/echo tails)
function trimTail(ch, minLen) {
  let end = ch[0].length;
  while (end > minLen && ch.every((c) => Math.abs(c[end - 1]) < 1e-4)) end--;
  return ch.map((c) => c.slice(0, end));
}
const withTail = (ch, sr, sec) => ch.map((c) => {
  const o = new Float32Array(c.length + Math.round(sr * sec));
  o.set(c);
  return o;
});

// ---- echo: feedback delay line ----
// seconds until the repeats fall to -60 dB, capped at 60 s (the live chain uses the same length)
const echoTail = ({ delayMs = 300, feedback = 40 }) =>
  Math.min(60, (delayMs / 1000) * Math.ceil(Math.log(1e-3) / Math.log(Math.max(feedback / 100, 0.01))) + 0.1);
// 0.5 s fade over the end of the tail (never into the original sound), so a capped tail does not click
function fadeEnd(ch, sr, from) {
  const end = ch[0].length, a = Math.max(from, end - Math.round(sr * 0.5));
  for (const c of ch) for (let i = a; i < end; i++) c[i] *= (end - i) / (end - a);
  return ch;
}
function echo(ch, sr, { delayMs = 300, feedback = 40, wet = 50 }) {
  const D = Math.max(1, Math.round(sr * delayMs / 1000)), fb = feedback / 100, w = wet / 100;
  const src = withTail(ch, sr, echoTail({ delayMs, feedback }));
  const out = src.map((x) => {
    const line = new Float32Array(x.length), y = new Float32Array(x.length);
    for (let i = 0; i < x.length; i++) {
      line[i] = i >= D ? x[i - D] + fb * line[i - D] : 0;
      y[i] = x[i] + w * line[i];
    }
    return y;
  });
  return fadeEnd(trimTail(out, ch[0].length), sr, ch[0].length);
}

// ---- reverb: Freeverb (8 lowpass-feedback combs + 4 allpasses per channel) ----
const COMBS = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617], ALLPASS = [556, 441, 341, 225], SPREAD = 23;
// the sample loop is Rust (src-tauri/wasm/src/rv.rs): the JS loop's steps and float32 stores, so the same bits, at
// 1.3x to 3x the speed (long decays most)
function reverb(ch, sr, { size = 60, decay = 60, wet = 30, bright = 50 }) {
  const scale = sr / 44100 * (0.5 + size / 100), fbk = 0.7 + 0.28 * decay / 100;
  const damp = 0.05 + 0.6 * (1 - bright / 100), w = wet / 100;
  const src = withTail(ch, sr, 1 + 5 * decay / 100), R = src[1] || src[0];
  const g = src[1] ? 1 : Math.SQRT1_2; // mono dry plays at -3 dB per side, like the track panner
  const n = src[0].length, out = [new Float32Array(n), new Float32Array(n)], m = WASM.get();
  const lens = Uint32Array.from([0, 1].flatMap((side) =>
    [...COMBS, ...ALLPASS].map((len) => Math.round((len + side * SPREAD) * scale))));
  const p = Float64Array.of(fbk, damp, w, g * (1 - w * 0.5)), buf = () => new Float32Array(STEP);
  WASM.withMem([lens, p, buf(), buf(), buf(), buf()], (pl, pp, a, b, oa, ob) => {
    const h = m.rv_new(pl, pp), view = (at, k) => new Float32Array(m.memory.buffer, at, k);
    for (let at = 0; at < n; at += STEP) {
      const k = Math.min(STEP, n - at);
      view(a, k).set(src[0].subarray(at, at + k)); view(b, k).set(R.subarray(at, at + k));
      m.rv_push(h, a, b, k, oa, ob);
      out[0].set(view(oa, k), at); out[1].set(view(ob, k), at);
    }
    m.rv_free(h);
  });
  return trimTail(out, ch[0].length); // always stereo, even from mono input
}

// ---- noise reduction: spectral gating against a noise profile ----
// 2048-sample Hann frames every 512, the gate, overlap-add: the loop is Rust (src-tauri/wasm/src/nr.rs through
// wasm.js) on real-input transforms (realfft). The window is made here: Math.cos is the engine's.
const N = 2048, HOP = 512, K = N / 2 + 1;
const HANN = Float32Array.from({ length: N }, (_, i) => 0.5 - 0.5 * Math.cos(2 * Math.PI * i / N));
// average magnitude of the frames fully inside the piece (zero-padded edge frames read too quiet); a piece shorter
// than one frame uses the padded ones
function noiseProfile(ch) {
  const w = WASM.get(); let frames = 0;
  return WASM.withMem([HANN, new Float64Array(K), new Float32Array(STEP + N)], (h, mag, pin) => {
    for (const c of ch) {
      let x = c;
      if (c.length < N) { x = new Float32Array(c.length + 2 * N); x.set(c, N); }
      for (let at = 0, n; at + N <= x.length; at += n * HOP) {
        const part = x.subarray(at, at + STEP + N - HOP);
        new Float32Array(w.memory.buffer, pin, part.length).set(part);
        frames += n = w.nr_profile(h, pin, part.length, mag);
      }
    }
    return Float32Array.from(new Float64Array(w.memory.buffer, mag, K), (m) => m / Math.max(1, frames));
  });
}
// a bin whose time-smoothed magnitude is over profile * sensitivity stays; the others drop by `reduction` dB, with
// the gains smoothed across bins and in time (fast open, slower close)
function noiseReduce(ch, sr, { profile, reduction = 12, sensitivity = 6 }) {
  if (!profile) throw new Error('잡음 프로필이 없어요');
  const w = WASM.get(), floor = dbToLin(-reduction), th = dbToLin(sensitivity);
  const pr = Float64Array.from({ length: K }, (_, k) => profile[k]); // a missing bin is NaN: never opens
  const mem = [HANN, pr, new Float32Array(STEP), new Float32Array(STEP + N + HOP)];
  return WASM.withMem(mem, (h, p, pin, pout) => ch.map((c) => {
    const y = new Float32Array(c.length), k = w.nr_new(h, p, th, floor);
    let made = 0;
    const take = (n) => { // the module's finished samples; the last ones run past the channel's end
      const m = Math.min(n, y.length - made);
      y.set(new Float32Array(w.memory.buffer, pout, m), made); made += m;
    };
    for (let at = 0; at < c.length; at += STEP) {
      const part = c.subarray(at, at + STEP);
      new Float32Array(w.memory.buffer, pin, part.length).set(part);
      take(w.nr_push(k, pin, part.length, pout));
    }
    take(w.nr_end(k, pout));
    return y;
  }));
}

module.exports = {
  gain, normalize, fadeIn, fadeOut, silence, reverse, tempo, pitch, eq, eqStages, biquadMag, compressor, echo, reverb,
  echoTail, noiseProfile, noiseReduce, peak, biquad, runBiquads, biquadSteps, STEP,
  SIZES: { nrN: N, nrHop: HOP, combs: COMBS.length, lines: COMBS.length + ALLPASS.length }, // wasm sizes()
};
