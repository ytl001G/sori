// Destructive effects (src/core/effects.js).
const { assert, E, FX, t, sine, rms, sr } = require('./helpers');

t('gain / normalize / fades / reverse', () => {
  const x = [sine(4800, 440, sr, 0.25)];
  assert(Math.abs(FX.peak(FX.normalize(x, sr, { db: 0 })) - 1) < 1e-6);
  assert(Math.abs(FX.peak(FX.gain(x, sr, { db: 6 })) / FX.peak(x) - 1.995) < 0.01);
  const f = FX.fadeIn([new Float32Array(11).fill(1)]);
  assert.strictEqual(f[0][0], 0); assert.strictEqual(f[0][10], 1);
  assert.strictEqual(FX.reverse([Float32Array.of(1, 2, 3)])[0][0], 3);
  assert.strictEqual(x[0][0], 0); // input untouched
});
t('fade shapes: envelope values, dense breakpoints for the graph, fade effect, clamp drops linear/unknown', () => {
  const one = new Float32Array(1000).fill(1);
  const mk = (s, o) => ({ ...E.makeClip(E.makeSource([one]), 0, 'c'), fadeIn: 100, fadeOut: 100, fadeInShape: s,
    fadeOutShape: o });
  const at = (s, k, out) => E.envAt(mk(out ? undefined : s, out ? s : undefined), [100, 100], k);
  const close = (a, b) => assert(Math.abs(a - b) < 1e-9, a + ' vs ' + b);
  close(at(undefined, 50), 0.5); close(at('smooth', 50), 0.5); close(at('fast', 50), 0.875);
  close(at('slow', 50), 0.125);
  close(at('fast', 925, true), 0.75 ** 3); close(at('slow', 925, true), 1 - 0.25 ** 3);
  close(at('linear', 925, true), 0.75);
  for (const s of ['smooth', 'fast', 'slow']) { // straight ramps between breakpoints follow the curve
    const c = mk(s, s), br = E.envBreaks(c, [100, 100]); let err = 0;
    assert(br.length >= 64, 'breaks ' + br.length);
    for (let i = 0; i + 1 < br.length; i++) for (let k = Math.ceil(br[i]); k <= br[i + 1]; k++) {
      const u = (k - br[i]) / (br[i + 1] - br[i] || 1), lin = E.envAt(c, [100, 100], br[i]) * (1 - u)
        + E.envAt(c, [100, 100], br[i + 1]) * u;
      err = Math.max(err, Math.abs(lin - E.envAt(c, [100, 100], k)));
    }
    assert(err < 0.003, s + ' max error ' + err);
  }
  assert.strictEqual(E.envBreaks(mk(), [100, 100]).length, 4);
  const f = FX.fadeIn([new Float32Array(11).fill(1)], 48000, { shape: 'slow' }),
    g = FX.fadeOut([new Float32Array(11).fill(1)], 48000, { shape: 'fast' });
  close(f[0][5], 0.125); close(g[0][5], 0.125); assert.strictEqual(f[0][10], 1); assert.strictEqual(g[0][10], 0);
  const wide = mk('slow', 'slow'); // widened into a crossfade (effective 200 > own 100): stays linear
  close(E.envAt(wide, [200, 100], 100), 0.5);
  assert.deepStrictEqual(E.envBreaks(wide, [200, 100]).filter((k) => k <= 200), [0, 200]);
  const cl = E.clampFades({ ...mk('linear', 'nope') });
  assert(!('fadeInShape' in cl) && !('fadeOutShape' in cl), 'clamp keeps only curved shapes');
});
t('tempo changes length, pitch keeps length', () => {
  const x = [sine(sr, 440, sr)];
  const fast = FX.tempo(x, sr, { percent: 200 });
  assert.strictEqual(fast[0].length, sr / 2);
  assert(rms(fast[0].subarray(1000, 20000)) > 0.25);
  const up = FX.pitch(x, sr, { semitones: 12 });
  assert.strictEqual(up[0].length, sr);
  assert(rms(up[0].subarray(5000, 40000)) > 0.25);
});
t('eq: lowcut kills 50 Hz, keeps 2 kHz', () => {
  const lo = FX.eq([sine(sr, 50, sr)], sr, { lowcut: 400 })[0],
    hi = FX.eq([sine(sr, 2000, sr)], sr, { lowcut: 400 })[0];
  assert(rms(lo.subarray(10000)) < 0.03); assert(rms(hi.subarray(10000)) > 0.33);
  const boost = FX.eq([sine(sr, 1000, sr)], sr, { mid: 6 })[0];
  assert(rms(boost.subarray(10000)) / rms(sine(sr, 1000, sr)) > 1.8);
});
t('compressor reduces loud parts only', () => {
  const loud = FX.compressor([sine(sr, 300, sr, 0.9)], sr, { threshold: -20, ratio: 4 })[0];
  const quiet = FX.compressor([sine(sr, 300, sr, 0.02)], sr, { threshold: -20, ratio: 4 })[0];
  assert(FX.peak([loud.subarray(10000)]) < 0.4);
  assert(Math.abs(FX.peak([quiet.subarray(10000)]) - 0.02) < 0.002);
});
t('echo and reverb add a tail, keep start', () => {
  const imp = new Float32Array(4800); imp[0] = 1;
  const e = FX.echo([imp], sr, { delayMs: 50, feedback: 50, wet: 100 })[0];
  assert(e.length > imp.length); assert(Math.abs(e[2400] - 1) < 1e-6); assert(Math.abs(e[4800] - 0.5) < 1e-6);
  const r = FX.reverb([sine(4800, 440, sr)], sr, {});
  assert.strictEqual(r.length, 2); assert(r[0].length > 4800);
  assert(rms(r[0].subarray(4800, 9600)) > 0.001);
});
t('noise reduction lowers noise, keeps tone', () => {
  let seed = 1; const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647 - 0.5) * 0.1;
  const noise = Float32Array.from({ length: sr }, rnd);
  const prof = FX.noiseProfile([noise]);
  const mixed = Float32Array.from(sine(sr, 1000, sr, 0.5), (v) => v + rnd());
  const out = FX.noiseReduce([Float32Array.from(noise)], sr, { profile: prof, reduction: 18 })[0];
  assert(rms(out.subarray(4000, 44000)) < rms(noise) * 0.3, 'noise not reduced');
  const tone = FX.noiseReduce([mixed], sr, { profile: prof, reduction: 18 })[0];
  assert(rms(tone.subarray(4000, 44000)) > 0.33, 'tone lost');
  assert.strictEqual(tone.length, sr);
});
t('mono plays at -3 dB per side: reverb dry and a mono clip mixed with a stereo one', () => {
  const x = new Float32Array(4800).fill(0.5), near = (a, b) => assert(Math.abs(a - b) < 1e-6, a + ' vs ' + b);
  const r = FX.reverb([x], sr, { wet: 0 });
  near(r[0][100], 0.5 * Math.SQRT1_2); near(r[1][100], 0.5 * Math.SQRT1_2);
  near(FX.reverb([x, x], sr, { wet: 0 })[0][100], 0.5); // stereo dry unchanged
  const st = E.makeClip(E.makeSource([new Float32Array(100), new Float32Array(100)]), 0, 'st');
  const mono = E.makeClip(E.makeSource([new Float32Array(100).fill(1)]), 0, 'mono');
  const m = E.renderRegion([st, mono], 0, 100);
  near(m[0][50], Math.SQRT1_2); near(m[1][50], Math.SQRT1_2);
  near(E.renderRegion([mono], 0, 100)[0][50], 1); // mono alone stays mono
});
t('noise profile: a 0.1 s piece reads like a 1 s one', () => {
  let seed = 7; const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647 - 0.5) * 0.1;
  const long = Float32Array.from({ length: sr }, rnd), short = long.slice(0, Math.round(sr * 0.1));
  const sum = (p) => p.reduce((s, v) => s + v, 0);
  const db = 20 * Math.log10(sum(FX.noiseProfile([short])) / sum(FX.noiseProfile([long])));
  assert(Math.abs(db) < 0.5, db + ' dB');
  assert(sum(FX.noiseProfile([long.slice(0, 1000)])) > 0); // shorter than a frame: still a profile
});
t('wasm: the sizes the Rust loops were built with are the ones the JS side cuts and feeds by', () => {
  const m = require('../../src/core/wasm').get(), S = FX.SIZES, SP = require('../../src/core/spectro');
  const js = [require('../../src/core/loudness').TP_HALF, S.nrN, S.nrHop, SP.N, SP.HOP, S.combs, S.lines];
  assert.deepStrictEqual(js.map((_, i) => m.sizes(i)), js);
});
// the hashes are the plain-JS loops' that the Rust ones replaced: a port must not change a sample. Except the noise
// reduction: its transforms are realfft's now, on this sound at most 3e-8 from the old fft.js port's (-150 dB; on 120 s
// of louder noise one sample, 5e-10). The sound has no Math functions in it: words (a triangle tone under a ramp
// envelope) over room noise, digital silence, a click; longer than one feeding step.
function wasmCase() {
  const { sha1 } = require('../../src/core/sha1');
  const hash = (a) => sha1(new Uint8Array(a.buffer, a.byteOffset, a.byteLength));
  let seed = 7; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32) - 0.5;
  const voice = (len, g) => Float32Array.from({ length: len }, (_, i) => {
    if (i % 70000 > 60000) return 0;
    if (i % 91000 === 500) return 1;
    const env = Math.max(0, 1 - Math.abs((i % 18000) - 6000) / 6000), tri = Math.abs((i % 240) - 120) / 60 - 1;
    return g * (env * (0.4 * tri + 0.1 * rnd()) + 0.004 * rnd());
  });
  return { hash, ch: [voice(300007, 1), voice(300007, 0.5)] };
}
t('noise reduction, reverb: the WebAssembly loops give the bits the JS loops gave', () => {
  const { hash, ch } = wasmCase(), prof = FX.noiseProfile([ch[0].subarray(12500, 17900)]);
  assert.strictEqual(hash(prof), '89495640934c447c3b54ea52e9cbdeeb83d8e28a', 'profile');
  assert.deepStrictEqual(FX.noiseReduce(ch, 48000, { profile: prof, reduction: 18 }).map(hash),
    ['ee448431620cc79fee04811873af39aea8ede1e6', '317dcc43143e83cea0340093b635e984e4961800']);
  assert.strictEqual(FX.noiseReduce([new Float32Array(0)], 48000, { profile: prof })[0].length, 0);
  assert.deepStrictEqual(FX.reverb(ch, 48000, { size: 70, decay: 40, wet: 35, bright: 30 }).map(hash),
    ['b21853d76ae1639b2a171de19ba6b0a93b0a1e86', '3d38cb361cd3ad8d45fe1638d775e5a898873e97'], 'reverb');
  assert.deepStrictEqual(FX.reverb([ch[0]], 44100, {}).map(hash),
    ['85416f35bcf1a09a1b843c41d19d65efe4ffd86d', 'e31d7fb02ed97acdfd105ce1f10dc023f2549dc9'], 'reverb from mono');
});
t('eq, true peaks, limiter, 음량 맞추기: the WebAssembly loops give the bits the JS loops gave', async () => {
  const LD = require('../../src/core/loudness'), { hash, ch } = wasmCase();
  assert.deepStrictEqual(FX.eq(ch, 48000, { lowcut: 80, low: 3, mid: -4, high: 5, highcut: 16000 }).map(hash),
    ['15877fd781b4a5f343fd4308f5991bdf9b0eb00b', '74406a7fc73bb6e3468939b510eedce36f0c2df3'], 'eq');
  assert.strictEqual(hash(LD.peaks(ch, 0)), 'bc8e8772d0a6e259b533fdf64dd6258b33bd76d0', 'peaks');
  assert.strictEqual(hash(LD.peaks(ch, 0.3)), 'f9c00652e50834d6959a8cf781a7b119030a1b8c', 'peaks above a floor');
  assert.deepStrictEqual(LD.limit(ch.map((c) => c.map((v) => v * 3)), 48000, -1).map(hash),
    ['1893f077060b54438348ae75eb89ad7fbacf6e9a', '6538b7f7e23829fc69c3b9bfe217d95ccb3f7138'], 'limit');
  assert.strictEqual(LD.integrated(ch, 48000), -19.77416817290526);
  assert.deepStrictEqual((await LD.toLoudness(ch, 48000, -10)).map(hash),
    ['ed22a716798fc4533e9d6372b3cadc6ccb01da4b', 'af55ce2a10d0ff612298291e37350defd85af269'], 'toLoudness');
});
t('de-esser, hum, gate, spectrogram: the WebAssembly loops give the bits the JS loops gave; WAV bytes stay', () => {
  const V = require('../../src/core/voice'), IO = require('../../src/core/encoders'), { hash, ch } = wasmCase();
  assert.deepStrictEqual(V.deess(ch, 48000, { amount: 8, freq: 5000 }).map(hash),
    ['0d6d81645e4f1003b7592d5a3dce8eaed50b5796', '2a5958f5fb125d7ff9e38416ed5af2fa927ae3e0'], 'deess');
  assert.deepStrictEqual(V.hum(ch, 48000, { freq: 60, count: 5 }).map(hash),
    ['81b7f9a696274e6d50a5e74295bbc710f84a0a75', '11d0a6c84f392775d443d474af10d8a2f83d1cc1'], 'hum');
  assert.deepStrictEqual(V.gate(ch, 48000, { sound: -40, depth: -20 }).map(hash),
    ['aade045150f5120db405a0186940278b997903d2', '4c91b630adf7882c8b0b31d46d78388688bf6646'], 'gate');
  const SP = require('../../src/core/spectro'), src = { ch }, e = SP.get(src, 48000);
  while (e.done < e.cols) SP.computeCols(src, e, 100);
  assert.strictEqual(hash(e.data), '8a8414a1e51ffd6036d410544f93adfb10872d19', 'spectrogram');
  const hot = ch.map((c) => c.map((v) => v * 3)); // clips at both ends
  assert.strictEqual(hash(IO.encodeWav(hot, 48000, 16)), '3afa685a19c3b7d97dca9a2bf5dace2e1eac2771', '16 bits');
  assert.strictEqual(hash(IO.encodeWav(hot, 48000, 24)), 'a7e73551dabecb4764c09a4018f15d708a2d89c1', '24 bits');
  assert.strictEqual(hash(IO.encodeWav([ch[0]], 44100, 16)), 'e0bf111819d8279e330438a5909d9472d1fbd98e', 'mono');
});
t('echo tail runs to -60 dB (cap 60 s) and fades out at the end', () => {
  const imp = new Float32Array(480); imp[0] = 1;
  assert(Math.abs(FX.echoTail({ delayMs: 500, feedback: 50 }) - (0.5 * 10 + 0.1)) < 1e-9);
  assert.strictEqual(FX.echoTail({ delayMs: 2000, feedback: 90 }), 60);
  const e = FX.echo([imp], sr, { delayMs: 2000, feedback: 90, wet: 100 })[0];
  assert(e.length <= imp.length + 60 * sr); assert(Math.abs(e[e.length - 1]) < 1e-3);
  assert(Math.abs(e[2 * sr] - 1) < 1e-6); // first repeat untouched
});
