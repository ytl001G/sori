'use strict';
// The Rust kernels as one WebAssembly module (src-tauri/wasm, built by bundle.js into build/sori.wasm): sha1 for the
// screen, the noise reduction's frame loop. Plain C exports over the module's memory, no bindgen. Plain Node and
// workers compile it at first use (get); a page may not compile that much synchronously, so a page awaits load()
// once at start (app.js, cli/headless.js) and uses get() after it.
let w = null;
// the engine's own logarithm and power, for loops whose result must keep the bits Math gave (de.rs)
const IMPORTS = { math: { log10: Math.log10, pow: Math.pow } };
// the screen's bundles carry the bytes (esbuild's binary loader); elsewhere the file is read
const bytes = () => (globalThis.SORI_BUILD || globalThis.SORI_BUNDLED ? require('../../build/sori.wasm')
  : require('fs').readFileSync(require('path').join(__dirname, '../../build/sori.wasm')));

function get() {
  if (!w) w = new WebAssembly.Instance(new WebAssembly.Module(bytes()), IMPORTS).exports;
  return w;
}
async function load() {
  if (!w) w = (await WebAssembly.instantiate(bytes(), IMPORTS)).instance.exports;
}

// a block of the module's memory; alloc answers 0 when there is none left, and a write there would land on the
// module's own data (a wrong sound instead of an error)
function alloc(n) {
  const p = get().alloc(n);
  if (!p) throw new Error('메모리가 부족해요');
  return p;
}
// f(pointer, ...) with each typed array copied into the module's memory; freed after. Views on memory.buffer are
// made at each use: the buffer is a new one after the memory grows.
function withMem(arrays, f) {
  const m = get(), ps = arrays.map((a) => {
    const p = alloc(a.byteLength);
    new Uint8Array(m.memory.buffer, p, a.byteLength).set(new Uint8Array(a.buffer, a.byteOffset, a.byteLength));
    return p;
  });
  try { return f(...ps); } finally { ps.forEach((p, i) => m.free(p, arrays[i].byteLength)); }
}

// the trig table of an n-point FFT as fft.js builds it (cos, -sin of pi i / n): the Rust port of its transforms
// (src-tauri/wasm/src/fft.rs) takes it from here, so the values are the engine's Math.cos / Math.sin
const fftTable = (n) => Float64Array.from({ length: 2 * n }, (_, i) => {
  const a = Math.PI * (i & ~1) / n;
  return i & 1 ? -Math.sin(a) : Math.cos(a);
});

module.exports = { get, load, alloc, withMem, fftTable };
