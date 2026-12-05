// One worker of workers.js: runs require('./' + mod)[fn](...args) and hands the result's sample buffers back without
// copying them. A Web Worker with Node in Sori's windows, a worker_threads worker in plain Node.
const port = typeof postMessage === 'function' ? null : require('worker_threads').parentPort;
// a Web Worker without Node (the screen's): the LGPL libraries come as their own files next to build/worker.js (a
// worker's own worker runs from a blob: SORI_WORKER is the file's address, workers.js)
if (globalThis.SORI_BUNDLED) {
  const at = globalThis.SORI_WORKER || location.href;
  importScripts(...['lgpl/soundtouch.js', 'lgpl/lamejs.js'].map((f) => new URL(f, at).href));
}
globalThis.SORI_IN_WORKER = true; // voice.js: the sound a job got is its own (moved on, not copied)
const send = (m, list) => (port ? port.postMessage(m, list) : postMessage(m, list));
// listed by name (not require by path), so the screen's bundle can carry them
const MODS = {
  encoders: () => require('./encoders'), voicedit: () => require('./voicedit'),
  audiopack: () => require('./audiopack'), effects: () => require('./effects'), loudness: () => require('./loudness'),
};

// every typed array's buffer in x, once
function buffers(x, out = new Set()) {
  if (ArrayBuffer.isView(x)) out.add(x.buffer);
  else if (x && typeof x === 'object') for (const v of Object.values(x)) buffers(v, out);
  return out;
}
async function handle({ mod, fn, args }) {
  try {
    if (!Object.hasOwn(MODS, mod)) throw new Error('not a worker module: ' + mod);
    const out = await MODS[mod]()[fn](...args);
    send({ out }, [...buffers(out)]);
  } catch (e) { send({ error: e.message || String(e) }); }
}
if (port) port.on('message', handle); else onmessage = ({ data }) => handle(data);
