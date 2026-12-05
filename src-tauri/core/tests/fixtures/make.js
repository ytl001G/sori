// Parity fixtures for sori-core, made by the JS app's own modules: `node make.js` rewrites gen/ (committed).
// Deterministic made-up sound: sines at non-whole periods, a noise burst from a seeded generator, edge values.
// gen/manifest.json lists each case with the sha1 of the samples the JS decodes, so the Rust tests compare both ways.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const core = (m) => require(path.join(__dirname, '../../../../src/core', m));
const AP = core('audiopack'), IO = core('fileio'), E = core('edit'), P = core('fxparams'), SC = core('script');
const out = path.join(__dirname, 'gen');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(path.join(out, 'pool'), { recursive: true });
const put = (name, bytes) => fs.writeFileSync(path.join(out, name), bytes);
const sha = (b) => crypto.createHash('sha1').update(b).digest('hex');
const bytesOf = (chs) => Buffer.concat(chs.map((c) => Buffer.from(c.buffer, c.byteOffset, c.byteLength)));

let seed = 12345;
const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return (seed / 2147483648) * 2 - 1; };
const q16 = (v) => Math.round(v * 32768) / 32768;
const sig = (n, f) => Float32Array.from({ length: n }, (_, i) => f(i));
const burst = (i) => (i >= 1500 && i < 1800 ? 0.2 * rnd() : 0);
const edges = [1, -1, 1.5, -2, 0, -0, NaN, 0.5, 1e-9];
const odd = '"따옴표" \\ 줄\n바꿈\t탭\u0001\u007f \u{1F600}'; // JSON escapes, a surrogate pair in JS

const cases = {
  voice16: [sig(4200, (i) => q16(0.4 * Math.sin(i * 0.0731) + burst(i)))], // 16-bit exact, crosses a block
  stereo24: [sig(4200, (i) => 0.3 * Math.sin(i * 0.0517) + burst(i)),
    sig(4200, (i) => 0.25 * Math.sin(i * 0.0293 + 1))],
  loud: [sig(600, (i) => 1.5 * Math.sin(i * 0.05))], // |x| > 1: raw
  spikes: [sig(1600, (i) => (i % 777 === 0 ? (i % 2 ? -1 : 1) : 0))], // spikes in silence: the Rice escape
  tiny: [sig(1, () => 0.123456789)], // packs larger than raw: raw
  five: [sig(5, (i) => [0, 1, -1, 0.5, -0.25][i])],
  part513: [sig(513, (i) => 0.9 * Math.sin(i * 0.31)), sig(513, () => 0)],
  short: [sig(700, (i) => q16(0.3 * Math.sin(i * 0.11)))],
  short2: [sig(900, (i) => q16(0.2 * Math.sin(i * 0.07) + 0.1 * rnd()))],
  short3: [sig(800, (i) => q16(0.5 * Math.sin(i * 0.013)))],
};
const manifest = { pack: [], wav: [], vproj: {} };
for (const [name, chs] of Object.entries(cases)) {
  const blob = AP.pack(chs), dec = AP.unpack(blob, chs.length, chs[0].length);
  put(name + '.f32', bytesOf(chs)); put(name + '.pack', blob);
  manifest.pack.push({ name, channels: chs.length, length: chs[0].length, kind: blob[0], decoded: sha(bytesOf(dec)) });
}

// WAV: a stereo input with edge values (full scale, over, zeros, -0, NaN) at both depths
const wavin = [sig(1200, (i) => (i < edges.length ? edges[i] : 0.3 * Math.sin(i * 0.041))),
  sig(1200, (i) => (i % 500 === 0 ? 0 : 0.6 * Math.sin(i * 0.023) + 0.01 * rnd()))];
put('wavin.f32', bytesOf(wavin));
for (const bits of [16, 24]) {
  put(`wavin-${bits}.wav`, IO.encodeWav(wavin, 44100, bits));
  manifest.wav.push({ input: 'wavin', channels: 2, length: 1200, rate: 44100, bits, file: `wavin-${bits}.wav` });
}

// a plain project: 2 tracks, clips with fades and shapes, markers, effect settings
const source = (name, id) => Object.assign(E.makeSource(cases[name]), { id });
const clip = (s, start, name, offset, length, more) => ({ ...E.makeClip(s, start, name, offset, length), ...more });
function plain() {
  const a = source('voice16', 's1'), b = source('stereo24', 's2'), c = source('loud', 's3');
  const fx = P.defaultFx(P.TRACK_KINDS), master = P.defaultMaster();
  fx.comp = { ...fx.comp, on: true, ratio: 3 }; master.gainDb = -1.5;
  const t1 = { id: 't1', name: '보컬1', color: '#38BDF8', gain: 0.8, pan: 0.1 + 0.2 - 0.5, mute: false, solo: false,
    fx, clips: [clip(a, 0, '하나', 0, 4200, { fadeIn: 100, fadeOut: 240, fadeInShape: 'smooth' }),
      clip(b, 5000, '둘 ' + odd, 100, 3000, { gain: 1e-7 })] };
  const t2 = { id: 't2', name: '트랙 2', color: '#FB923C', gain: 1, pan: 0.3, mute: true, solo: false,
    fx: P.defaultFx(P.TRACK_KINDS), clips: [clip(b, 1200, '셋', 0, 4200, { fadeOut: 500, fadeOutShape: 'slow',
      gain: 0.5 }), clip(c, 9000, '넷', 0, 600, {})] };
  const markers = [{ id: 'm1', frame: 100, name: '시작' }, { id: 'm2', frame: 2400, name: '후렴 ' + odd }];
  return { sampleRate: 44100, bpm: 96.5, beats: 3, grid: 'beats', master, markers, tracks: [t1, t2] };
}
// a script project: the current line is the second, so its take's source comes first in the file
function script() {
  const { lines } = SC.fromTxt('캐릭터A: 하나\n캐릭터B: (웃음) 둘\n캐릭터A: 셋');
  const take = (id, n, s) => ({ id, name: '테이크 ' + n, color: '#A78BFA', gain: 1, pan: 0, mute: false, solo: false,
    fx: P.defaultFx(P.TRACK_KINDS), clips: [E.makeClip(s, 0, 'a')] });
  lines[0].takes = [take('k1', 1, source('short', 's4')), take('k2', 2, source('short2', 's5'))];
  lines[0].star = 'k2'; lines[0].state = 'redo';
  lines[1].takes = [take('k3', 1, source('short3', 's6'))];
  lines[2].memo = odd; lines[2].num = '1-01'; // a number kept as written
  lines[2].takes = [take('k4', 1, lines[0].takes[0].clips[0].src)]; // a source two lines share
  const fx = P.defaultFx(P.TRACK_KINDS); fx.eq = { ...fx.eq, on: true, low: 2.5 };
  const chars = Object.assign(Object.create(null), { 캐릭터A: { color: '#FB923C', fx },
    캐릭터B: { color: '#A78BFA', fx: P.defaultFx(P.TRACK_KINDS) } });
  return { sampleRate: 48000, bpm: 120, beats: 4, grid: 'time', master: P.defaultMaster(), markers: [],
    tracks: lines[1].takes, script: { lines, lineId: lines[1].id, chars } };
}
// a v1-v3 file as older Sori wrote it (test/unit/fileio.js legacy): the same JSON, float32 channels
function legacy(bytes, ver) {
  const { meta, dataStart } = IO.readHead(bytes);
  let off = 0;
  const chs = meta.sources.map((m) => AP.unpack(bytes.subarray(dataStart + m.byteOffset,
    dataStart + m.byteOffset + m.size), m.channels, m.length));
  meta.sources.forEach((m) => { m.byteOffset = off; delete m.size; off += m.channels * m.length * 4; });
  const json = new TextEncoder().encode(JSON.stringify(meta)), at = Math.ceil((12 + json.length) / 4) * 4;
  const o = new Uint8Array(at + off), v = new DataView(o.buffer);
  o.set(bytes.subarray(0, 4)); v.setUint32(4, ver, true); v.setUint32(8, json.length, true); o.set(json, 12);
  const f32 = new Float32Array(o.buffer, at, off / 4);
  meta.sources.forEach((m, i) => chs[i].forEach((c, k) => f32.set(c, m.byteOffset / 4 + k * m.length)));
  return o;
}

const decoded = (bytes, opts) => {
  const p = IO.loadProject(bytes, opts), all = new Map();
  for (const t of [...p.tracks, ...(p.script ? p.script.lines.flatMap((l) => l.takes) : [])]) {
    for (const c of t.clips) all.set(c.src, sha(bytesOf(c.src.ch)));
  }
  return [...all.values()];
};
const pb = IO.saveProject(plain()), sb = IO.saveProject(script()), thin = IO.saveThin(script());
put('project.vproj', pb); put('script.vproj', sb); put('thin.vproj', thin.bytes); put('legacy-v3.vproj', legacy(sb, 3));
for (const x of thin.blobs) fs.writeFileSync(path.join(out, 'pool', x.hash), x.blob);
manifest.vproj = { project: decoded(pb), script: decoded(sb) };
put('manifest.json', JSON.stringify(manifest, null, 1) + '\n');
