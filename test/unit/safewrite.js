// Atomic file writes and export names (src/core/safewrite.js).
const fs = require('fs');
const path = require('path');
const W = require('../../src/core/safewrite');
const { assert, t, cliDir } = require('./helpers');

const dir = path.join(cliDir, 'safewrite');
const left = () => fs.readdirSync(dir).filter((f) => f.endsWith('.tmp'));

t('safewrite: writes and replaces whole files; a failure leaves the old file and no temp', async () => {
  fs.mkdirSync(dir, { recursive: true });
  const f = path.join(dir, 'a.vproj');
  await W.writeAtomic(f, 'one');
  W.writeAtomicSync(f, 'two');
  await Promise.all([W.writeAtomic(f, 'x'.repeat(1e6)), W.writeAtomic(f, 'y'.repeat(1e6))]);
  const got = fs.readFileSync(f, 'utf8');
  assert(got === 'x'.repeat(1e6) || got === 'y'.repeat(1e6), 'two writes at once: one whole file, not a mix');
  fs.mkdirSync(path.join(dir, 'busy.vproj'));
  await assert.rejects(W.writeAtomic(path.join(dir, 'busy.vproj'), 'z'));
  assert.throws(() => W.writeAtomicSync(path.join(dir, 'busy.vproj'), 'z'));
  assert.deepStrictEqual(left(), [], 'no temp file left');
  assert.strictEqual(fs.readFileSync(f, 'utf8').length, 1e6, 'the target untouched');
});
t('cli export: a failure removes the parts and the folders the export made, not one that was there', async () => {
  const { writeAll } = require('../../src/cli/project');
  const out = path.join(dir, 'export'), f = (...p) => path.join(out, ...p);
  fs.mkdirSync(f('old'), { recursive: true });
  const files = [f('new', 'A', 'a-001.wav'), f('new', 'B', 'b-001.wav'), f('old', 'c.wav')];
  const make = (i) => (i === 1 ? Promise.reject(new Error('render failed')) : 'x');
  await assert.rejects(writeAll(files, make, 1), /render failed/);
  assert.deepStrictEqual(fs.readdirSync(out), ['old'], 'new/A, new/B and new are gone');
  assert.deepStrictEqual(fs.readdirSync(f('old')), [], 'no part left');
  await writeAll(files, () => 'x');
  assert(files.every((x) => fs.readFileSync(x, 'utf8') === 'x'), 'written when all succeed');
});
t('safewrite: names Windows sees as the same file get (2), (3)', () => {
  const p = (n) => path.join('out', n);
  const { uniquePaths } = require('../../src/core/disk');
  assert.deepStrictEqual(uniquePaths([p('캐릭터A-001.wav'), p('캐릭터a-001.wav'), p('캐릭터A-001.WAV'), p('b.wav')]),
    [p('캐릭터A-001.wav'), p('캐릭터a-001 (2).wav'), p('캐릭터A-001 (3).WAV'), p('b.wav')]);
});
t('safewrite: newFolders ends at a drive that is not there (no endless loop)', async () => {
  const drive = [...'ZYXWVUTSRQPONMLKJIHG'].map((c) => c + ':/').find((d) => !fs.existsSync(d));
  if (process.platform !== 'win32' || !drive) return; // every letter taken: nothing to check here
  assert.deepStrictEqual(await require('../../src/core/disk').newFolders([path.join(drive, 'a', 'b', 'x.wav')]),
    [path.join(drive, 'a', 'b'), path.join(drive, 'a')]);
});

t('safewrite: a first write removes temps killed writes left; not a running one\'s, not a user\'s', async () => {
  const d = path.join(cliDir, 'stale'), dead = require('child_process').spawnSync(process.execPath, ['-e', '']).pid;
  fs.mkdirSync(d, { recursive: true });
  const mine = `a.vproj.${process.pid}.999.tmp`, user = ['notes.tmp', `notes.${dead}.11.tmp`]; // not Sori's
  for (const f of [`a.vproj.${dead}.3.tmp`, `b.snd.${dead}.12.tmp`, `c.WAV.part.${dead}.1.tmp`, mine, ...user]) {
    fs.writeFileSync(path.join(d, f), 'x');
  }
  await W.writeAtomic(path.join(d, 'c.vproj'), 'new');
  assert.deepStrictEqual(fs.readdirSync(d).sort(), [mine, 'c.vproj', ...user].sort());
});
t('recspool: a recording cut off by a crash reads back whole frames; a kept take leaves no folder', async () => {
  const SP = require('../../src/core/recspool');
  const d = path.join(dir, 'recording'), rec = { chunks: [], channels: 2 };
  const chunk = (n, v) => [Float32Array.from({ length: n }, (_, i) => v + i / 1000), new Float32Array(n).fill(-v)];
  SP.start(d, rec, { sr: 44100, time: 5 }, 5);
  rec.chunks.push(chunk(7, 0.1), chunk(3, 0.2));
  await new Promise((r) => setTimeout(r, 40)); // a part goes out
  rec.chunks.push(chunk(5, 0.3));
  SP.stop(true);
  const got = await SP.read(d);
  assert.deepStrictEqual(got.meta, { sr: 44100, time: 5, channels: 2 });
  const parts = fs.readdirSync(d).filter((f) => f.endsWith('.f32'));
  assert.strictEqual(parts.length, 2, 'one part by the timer, one at stop');
  const all = [0, 1].map((k) => Float32Array.from(rec.chunks.flatMap((c) => [...c[k]])));
  assert.deepStrictEqual(got.ch, all);
  // the crash came in the middle of the last part: 3 bytes short of its last frame
  const last = path.join(d, '000002.f32');
  fs.truncateSync(last, fs.statSync(last).size - 3);
  const cut = await SP.read(d);
  assert.deepStrictEqual(cut.ch, all.map((c) => c.subarray(0, 14)));
  // a split that failed: the take is put aside whole, for the next start to offer
  await SP.aside(d);
  const kept = fs.readdirSync(dir).find((f) => /^recording-kept-\d+$/.test(f));
  assert(kept && !fs.existsSync(d), 'put aside');
  assert.deepStrictEqual((await SP.read(path.join(dir, kept))).ch, all.map((c) => c.subarray(0, 14)));
  // a take still in the folder when the next recording starts (its setting aside failed) is kept, not replaced
  fs.mkdirSync(d); fs.writeFileSync(path.join(d, 'meta.json'), '{}');
  SP.start(d, { chunks: [], channels: 1 }, { sr: 48000, time: 6 });
  SP.stop();
  await SP.clear();
  assert.strictEqual(fs.readdirSync(dir).filter((f) => /^recording-kept-\d+$/.test(f)).length, 2, 'kept beside');
  // a meta.json that cannot be read (here a folder) throws, never "nothing there": the caller would delete the take
  fs.mkdirSync(path.join(dir, 'bad', 'meta.json'), { recursive: true });
  assert(await SP.read(path.join(dir, 'bad')).then(() => false, () => true), 'an unreadable take is an error');
  await SP.clear();
  assert(!fs.existsSync(d), 'cleared');
  assert.strictEqual(await SP.read(d), null);
});
t('safeName: no parent folder, no device name, no dot Windows would drop', () => {
  const { safeName } = require('../../src/core/disk');
  assert.deepStrictEqual(['..', 'CON', 'nul.txt', '끝. ', 'a/b', 'COM10', ''].map(safeName),
    ['구간', '_CON', '_nul.txt', '끝', 'a_b', 'COM10', '구간']);
});
