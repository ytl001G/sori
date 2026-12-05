'use strict';
// A recording in flight also goes to disk: <dir>/meta.json, then every 10 s the chunks since the last time as one
// numbered part of interleaved float32. A crash or a power cut then loses seconds, not the take: the next start
// reads the folder back (read) and offers it. A stop whose take was kept removes the folder (clear). One recording
// at a time (the engine allows no second one).
const path = require('path');
const { disk } = require('./disk');

const EVERY_MS = 10000;
let chain = Promise.resolve(), dir = null, stopNow = () => {};
// in order, one at a time; a failed write never stops the recording itself
const then = (f) => { chain = chain.then(f).catch(() => {}); return chain; };

// chunks[at...] (each an array of channels) as one interleaved array
function weave(chunks, at, channels) {
  let len = 0;
  for (let i = at; i < chunks.length; i++) len += chunks[i][0].length;
  const out = new Float32Array(len * channels);
  for (let i = at, o = 0; i < chunks.length; o += chunks[i++][0].length) {
    for (let k = 0; k < channels; k++) {
      const d = chunks[i][k];
      for (let j = 0; j < d.length; j++) out[(o + j) * channels + k] = d[j];
    }
  }
  return out;
}
// rec: the engine's recording ({ chunks, channels }; chunks only grow while it runs). meta: { sr, time }
function start(folder, rec, meta, every = EVERY_MS) {
  let at = 0, n = 0;
  dir = folder;
  const flush = () => {
    if (rec.chunks.length === at) return;
    const data = weave(rec.chunks, at, rec.channels), name = String(++n).padStart(6, '0') + '.f32';
    at = rec.chunks.length;
    then(() => disk().writeFile(path.join(folder, name), new Uint8Array(data.buffer)));
  };
  then(async () => {
    await disk().rm(folder, true);
    await disk().mkdir(folder);
    await disk().writeFile(path.join(folder, 'meta.json'), JSON.stringify({ ...meta, channels: rec.channels }));
  });
  const timer = setInterval(flush, every);
  stopNow = (last) => { clearInterval(timer); stopNow = () => {}; if (last) flush(); };
}
// before the engine joins the chunks (it empties them). last: write what is left too (a recording that stays only in
// memory after its stop: 이어 녹음 until its pieces are applied)
const stop = (last = false) => stopNow(last);
const clear = (folder = dir) => (folder ? then(() => disk().rm(folder, true)) : chain);

// { meta, ch } of the folder a run left behind, or null (none, or nothing usable in it)
async function read(folder) {
  await chain;
  let meta, parts;
  try {
    meta = JSON.parse(await disk().readText(path.join(folder, 'meta.json')));
    const names = (await disk().readdir(folder)).filter((x) => x.endsWith('.f32')).sort();
    parts = await Promise.all(names.map(async (x) => {
      const p = path.join(folder, x), s = await disk().stat(p);
      return { p, frames: Math.floor(s.size / 4 / meta.channels) }; // a part cut short by the crash: whole frames
    }));
  } catch { return null; }
  const k = meta.channels, len = parts.reduce((s, x) => s + x.frames, 0);
  if (![1, 2].includes(k) || !(meta.sr > 0) || !len) return null;
  const ch = Array.from({ length: k }, () => new Float32Array(len));
  let o = 0;
  for (const { p, frames } of parts) { // one part in memory at a time
    const b = await disk().readFile(p);
    const f = new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + frames * 4 * k));
    for (let j = 0; j < frames; j++) for (let c = 0; c < k; c++) ch[c][o + j] = f[j * k + c];
    o += frames;
  }
  return { meta, ch };
}

module.exports = { start, stop, clear, read };
