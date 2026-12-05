'use strict';
// SHA-1, fed in steps: names a sound blob in the backup pool and a backup group. Node (CLI, tests): its crypto. The
// screen has no Node (Electron's and Tauri's page): the same sha1 as sori-core, built to WebAssembly (src-tauri/wasm,
// bundle.js -> build/sha1.wasm) and loaded once at start (load, app.js); about 4x faster than plain JS. WebCrypto has
// no step-by-step digest and blobs reach hundreds of MB.
const STEP = 1 << 22; // bytes copied into the module per call: its memory stays one step
let w = null, scratch = 0;
const enc = new TextEncoder();
const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

// the screen: instantiate the module (async: a page may not compile WebAssembly over 4 KB synchronously)
async function load(bytes) {
  w = (await WebAssembly.instantiate(bytes, {})).instance.exports;
  scratch = w.alloc(STEP);
}

function wasmHasher() {
  if (!w) throw new Error('sha1: the WebAssembly module is not loaded');
  const h = w.sha1_new();
  return {
    update(x) {
      const b = typeof x === 'string' ? enc.encode(x) : x;
      for (let at = 0; at < b.length; at += STEP) {
        const part = b.subarray(at, at + STEP);
        new Uint8Array(w.memory.buffer, scratch, part.length).set(part); // memory.buffer may be new after a grow
        w.sha1_update(h, scratch, part.length);
      }
      return this;
    },
    digest() {
      const out = w.alloc(20);
      w.sha1_digest(h, out);
      const d = hex(new Uint8Array(w.memory.buffer, out, 20));
      w.free(out, 20);
      return d;
    },
  };
}

function create() {
  if (globalThis.soriHost) return wasmHasher();
  const h = require('crypto').createHash('sha1');
  return { update(x) { h.update(x); return this; }, digest: () => h.digest('hex') };
}
const sha1 = (bytes) => create().update(bytes).digest();

module.exports = { create, sha1, load, wasmHasher };
