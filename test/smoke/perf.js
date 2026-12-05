// App speed on a real-sized project (only with SORI_PERF=<a copy of a .vproj>; the copy is opened and saved): open,
// line switches (cold: first visit, warm: again), the timeline paint, save. Numbers go to the smoke log.
const { state } = require('../../src/core/state');
const C = require('../../src/ui/commands');
const SC = require('../../src/core/script');
const timeline = require('../../src/ui/timeline');
const { log, painted, assert, dir } = require('./kit');
const path = require('path');
const { disk } = require('../../src/core/disk');

const ms = (t) => Math.round(performance.now() - t);
// the page has no Node (no process.memoryUsage): Chromium's JS heap, not the whole process
const mb = () => Math.round(((performance.memory && performance.memory.usedJSHeapSize) || 0) / 1048576) + ' MB heap';
const stats = (xs) => `avg ${Math.round(xs.reduce((a, b) => a + b, 0) / xs.length)} ms, max ${Math.max(...xs)} ms`;
async function visit(ids) {
  const go = [], paint = [];
  for (const id of ids) {
    let t = performance.now();
    await C.goLine(id); go.push(ms(t));
    t = performance.now(); timeline.draw(); paint.push(ms(t));
    await painted();
  }
  return `goLine ${stats(go)} · timeline paint ${stats(paint)}`;
}

// SORI_DISK=<a big file>: the host's file reads, whole and in the 4 MB steps files.js opens a project with; writes
async function diskSpeed(f) {
  const size = (await disk().stat(f)).size, STEP = 4 << 20;
  let t = performance.now(); const whole = await disk().readFile(f); const a = ms(t);
  t = performance.now(); let got = 0;
  for (let at = 0; at < size; at += STEP) got += (await disk().readRange(f, at, STEP)).length;
  const b = ms(t), mbs = (x) => Math.round(size / 1048576 / (x / 1000));
  assert(whole.length === size && got === size, 'read all');
  const out = path.join(dir, 'disk-speed.bin');
  t = performance.now(); await disk().writeFile(out, whole); const c = ms(t);
  t = performance.now(); await disk().writeAtomic(out, whole); const d = ms(t);
  assert((await disk().stat(out)).size === size, 'wrote all');
  await disk().rm(out);
  log.push(`disk ${Math.round(size / 1048576)} MB: readFile ${a} ms (${mbs(a)} MB/s), `
    + `4 MB steps ${b} ms (${mbs(b)} MB/s), writeFile ${c} ms (${mbs(c)} MB/s), writeAtomic ${d} ms (${mbs(d)} MB/s)`);
}

module.exports = [
  ['perf: host file reads and writes (SORI_DISK)', async () => {
    if (process.env.SORI_DISK) await diskSpeed(process.env.SORI_DISK);
  }],
  ['perf: open, line switches, paint, save', async () => {
    if (!process.env.SORI_PERF) return;
    let t = performance.now();
    await C.openProject(process.env.SORI_PERF); await painted();
    assert(state.project.script, 'a script project');
    log.push(`perf open: ${ms(t)} ms, ${SC.linesNow(state.project).length} lines, ${mb()}`);
    t = performance.now(); for (let i = 0; i < 20; i++) await painted();
    log.push(`perf frame: ${Math.round(ms(t) / 20)} ms`);
    const ids = SC.linesNow(state.project).filter(SC.starTake).map((l) => l.id).slice(0, 40);
    log.push(`perf cold (40 lines): ${await visit(ids)}, ${mb()}`);
    log.push(`perf warm (same 40): ${await visit(ids)}, ${mb()}`);
    t = performance.now(); await C.run('save');
    log.push(`perf save: ${ms(t)} ms`);
  }],
];
