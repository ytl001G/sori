// Sample memory for playback: Source -> AudioBuffer, decoding, and one copy of the samples, not two (see
// architecture.md, Sound graph). Used by engine.js.
const PK = require('../core/parked');
const { toStereo } = require('../core/downmix');

let rate = () => 48000; // the live context's rate (engine.js sets it)
const setRate = (f) => { rate = f; };
// Source -> AudioBuffer. Only sources of the current project are kept (pruned on play/mixdown and in sweep), so undo
// history does not hold a second copy of every old take.
const bufCache = new Map();
const sources = (tracks) => new Set(tracks.flatMap((t) => t.clips.map((c) => c.src)));
function prune(tracks, live = sources(tracks)) {
  for (const s of bufCache.keys()) if (!live.has(s)) bufCache.delete(s);
}
// every few seconds (app.js): takes out of the project let go of their samples after a while (core/parked.js), and
// of their buffers at the same time, as both share the arrays: an old buffer never stays beside newly decoded ones
function sweep(tracks, now) {
  const live = sources(tracks);
  PK.sweep(live, now); prune(tracks, live);
  return live;
}

const clear = () => bufCache.clear();

// sample arrays that are an AudioBuffer's own (decoded files): playback uses that buffer, no copy
const owner = new WeakMap();
async function decode(ctx, arrayBuffer) {
  const b = await ctx.decodeAudioData(arrayBuffer);
  const ch = Array.from({ length: b.numberOfChannels }, (_, k) => b.getChannelData(k));
  // a NaN or an infinity in a file (float WAV) would run on through every filter after it (a lowcut turns the
  // rest of the take into NaN): such a sample is silence
  for (const c of ch) for (let i = 0; i < c.length; i++) if (!Number.isFinite(c[i])) c[i] = 0;
  if (ch.length > 2) return toStereo(ch); // more channels: core/downmix.js
  owner.set(ch[0], b);
  return ch;
}
// saved takes decode straight into an AudioBuffer's arrays too
PK.setAlloc((n, length) => {
  const b = new AudioBuffer({ numberOfChannels: n, length, sampleRate: rate() });
  const ch = Array.from({ length: n }, (_, k) => b.getChannelData(k));
  owner.set(ch[0], b);
  return ch;
});

// AudioBuffers are not tied to a context, so one buffer serves playback and offline mixdown. The source then uses
// the buffer's own arrays (sources never change their samples): one copy of the sound in memory, not two
function bufferFor(c, src) {
  let b = bufCache.get(src);
  if (b) return b;
  const ch = src.ch, own = owner.get(ch[0]);
  const mine = own && own.sampleRate === c.sampleRate && own.numberOfChannels === ch.length
    && ch.every((d, k) => own.getChannelData(k) === d);
  if (mine) b = own;
  else {
    b = new AudioBuffer({ numberOfChannels: ch.length, length: ch[0].length, sampleRate: c.sampleRate });
    ch.forEach((d, k) => b.copyToChannel(d, k));
    PK.adopt(src, ch.map((_, k) => b.getChannelData(k)));
    owner.set(b.getChannelData(0), b);
  }
  bufCache.set(src, b);
  return b;
}

// a recording's chunks (engine.stopRecording) as one array per channel, the first `skip` frames left out. Each chunk
// goes as soon as it is copied: one copy of the take, not two (a 60 min mono take stopped at 1.38 GB, was 2.07 GB with
// a join, then a cut)
function join(chunks, channels, length, skip) {
  const out = Array.from({ length: channels }, () => new Float32Array(length - skip));
  for (let i = 0, o = -skip; i < chunks.length; i++) {
    const c = chunks[i], n = c[0].length;
    chunks[i] = null;
    if (o + n > 0) out.forEach((d, k) => d.set(o < 0 ? c[k].subarray(-o) : c[k], Math.max(0, o)));
    o += n;
  }
  return out;
}

module.exports = { decode, bufferFor, prune, sweep, clear, setRate, join };
