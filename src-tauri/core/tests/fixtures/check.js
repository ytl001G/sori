// `node check.js expected.vproj actual.vproj [poolDir]`: loads both with the JS app's fileio and exits 1 unless
// they open to the same project (everything but runtime ids; sound compared by the sha1 of its samples).
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const IO = require(path.join(__dirname, '../../../../src/core/fileio'));

const [want, got, poolDir] = process.argv.slice(2);
const sha = (chs) => crypto.createHash('sha1')
  .update(Buffer.concat(chs.map((c) => Buffer.from(c.buffer, c.byteOffset, c.byteLength)))).digest('hex');
const clip = (c) => ({ name: c.name, start: c.start, offset: c.offset, length: c.length, gain: c.gain,
  fadeIn: c.fadeIn, fadeOut: c.fadeOut, fadeInShape: c.fadeInShape, fadeOutShape: c.fadeOutShape,
  channels: c.src.ch.length, sound: sha(c.src.ch) });
const track = (t) => ({ name: t.name, color: t.color, gain: t.gain, pan: t.pan, mute: t.mute, solo: t.solo, fx: t.fx,
  clips: t.clips.map(clip) });
const line = (l) => ({ char: l.char, num: l.num, text: l.text, memo: l.memo, state: l.state,
  star: l.takes.findIndex((t) => t.id === l.star), takes: l.takes.map(track) });
function view(file) {
  const pool = poolDir && ((h) => fs.readFileSync(path.join(poolDir, h)));
  const p = IO.loadProject(new Uint8Array(fs.readFileSync(file)), { pool }), s = p.script;
  return {
    sampleRate: p.sampleRate, bpm: p.bpm, beats: p.beats, grid: p.grid, master: p.master,
    markers: p.markers.map((m) => ({ frame: m.frame, name: m.name })), tracks: p.tracks.map(track),
    script: s && { line: s.lines.findIndex((l) => l.id === s.lineId), chars: s.chars, lines: s.lines.map(line) },
    damaged: p.damaged,
  };
}

const a = JSON.stringify(view(want)), b = JSON.stringify(view(got));
if (a !== b) {
  let i = 0;
  while (a[i] === b[i]) i++;
  const near = (s) => s.slice(Math.max(0, i - 60), i + 60);
  console.error(`differs at ${i}:\n  want ${near(a)}\n  got  ${near(b)}`);
  process.exit(1);
}
console.log(`same project (${a.length} chars of JSON)`);
