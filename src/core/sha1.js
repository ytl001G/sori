'use strict';
// SHA-1 in plain JS, fed in steps: names a sound blob in the backup pool and a backup group. Node's crypto is not
// there in a page without Node (Tauri's WebView2), and WebCrypto has no step-by-step digest (blobs reach hundreds
// of MB).

// one 64-byte block at b[at] into the state h (w: the 80-word schedule, reused)
function compress(h, w, b, at) {
  for (let i = 0; i < 16; i++, at += 4) w[i] = (b[at] << 24) | (b[at + 1] << 16) | (b[at + 2] << 8) | b[at + 3];
  for (let i = 16; i < 80; i++) {
    const x = w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16];
    w[i] = (x << 1) | (x >>> 31);
  }
  let a = h[0], b2 = h[1], c = h[2], d = h[3], e = h[4], t;
  // four loops, one per round function: no branch per step (about 3x faster)
  for (let i = 0; i < 20; i++) {
    t = (((a << 5) | (a >>> 27)) + ((b2 & c) | (~b2 & d)) + e + 0x5a827999 + w[i]) | 0;
    e = d; d = c; c = (b2 << 30) | (b2 >>> 2); b2 = a; a = t;
  }
  for (let i = 20; i < 40; i++) {
    t = (((a << 5) | (a >>> 27)) + (b2 ^ c ^ d) + e + 0x6ed9eba1 + w[i]) | 0;
    e = d; d = c; c = (b2 << 30) | (b2 >>> 2); b2 = a; a = t;
  }
  for (let i = 40; i < 60; i++) {
    t = (((a << 5) | (a >>> 27)) + ((b2 & c) | (b2 & d) | (c & d)) + e + 0x8f1bbcdc + w[i]) | 0;
    e = d; d = c; c = (b2 << 30) | (b2 >>> 2); b2 = a; a = t;
  }
  for (let i = 60; i < 80; i++) {
    t = (((a << 5) | (a >>> 27)) + (b2 ^ c ^ d) + e + 0xca62c1d6 + w[i]) | 0;
    e = d; d = c; c = (b2 << 30) | (b2 >>> 2); b2 = a; a = t;
  }
  h[0] += a; h[1] += b2; h[2] += c; h[3] += d; h[4] += e;
}

function create() {
  const h = new Int32Array([0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0]);
  const w = new Int32Array(80), block = new Uint8Array(64);
  let fill = 0, total = 0;
  function update(bytes) {
    if (typeof bytes === 'string') bytes = new TextEncoder().encode(bytes);
    let i = 0;
    total += bytes.length;
    if (fill) {
      while (fill < 64 && i < bytes.length) block[fill++] = bytes[i++];
      if (fill < 64) return api;
      compress(h, w, block, 0); fill = 0;
    }
    for (; i + 64 <= bytes.length; i += 64) compress(h, w, bytes, i);
    while (i < bytes.length) block[fill++] = bytes[i++];
    return api;
  }
  function digest() {
    const bits = total * 8, tail = new Uint8Array(fill < 56 ? 64 - fill : 128 - fill), v = new DataView(tail.buffer);
    tail[0] = 0x80;
    v.setUint32(tail.length - 8, Math.floor(bits / 2 ** 32));
    v.setUint32(tail.length - 4, bits >>> 0);
    update(tail);
    return [...h].map((x) => (x >>> 0).toString(16).padStart(8, '0')).join('');
  }
  const api = { update, digest };
  return api;
}

const sha1 = (bytes) => create().update(bytes).digest();

module.exports = { create, sha1 };
