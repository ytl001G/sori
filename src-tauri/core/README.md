# sori-core

Sori's file formats in Rust, for the move from Electron to Tauri. Each module gives the same bytes as the JS module
it ports, for the same input:

| Module | Ports | What |
|---|---|---|
| `audiopack` | `src/core/audiopack.js` | pack / unpack a source's samples (16-bit exact, 24-bit, raw float32) |
| `wav` | `src/core/encoders.js` (WAV) | `encode_wav` (16-bit with the seeded TPDF dither, 24-bit rounded); `read_wav` (PCM 16/24, float32) |
| `vproj` | `src/core/fileio.js` | load / save .vproj v4 (v1-v3 load), backups (`save_thin`, `load` with a pool) |
| `safewrite` | `src/core/safewrite.js` | atomic write: temp file, fsync, rename |

```
cargo build --manifest-path src-tauri/core/Cargo.toml
cargo nextest run --manifest-path src-tauri/core/Cargo.toml
```

## Parity tests

`tests/fixtures/make.js` makes the fixtures in `tests/fixtures/gen/` with the JS app's own modules (made-up sound:
sines at non-whole periods, a seeded noise burst, edge values). Run it again after a JS format change and commit
`gen/`. The tests check both ways:

- `tests/parity.rs`: Rust packs, encodes and saves the same bytes as the JS; reads the JS files to the same samples
  (sha1 in `gen/manifest.json`); a JS .vproj opened and saved again is the same file.
- `tests/node_check.rs`: files Rust writes are opened by the JS fileio (`tests/fixtures/check.js`) and must give the
  same project as the JS fixture. Skipped with a note when `node` is missing.

What the Rust loader does not do (the JS loader does it when it opens a file Rust saved): clamp effect and master
settings (fxparams.js), clean script text (unescape, trim, length cuts) and renumber lines.

Loading keeps the file's bytes and each source's blob is a range of them; a source whose hash checks out is
decoded on first use (as JS), so `sori info` on a 60 min stereo take peaks at the file's size (765 MB, 1.7 s; it
was 2.0 GB, 6.8 s decoding all). An old file's source (no hash) is still decoded on load: unpacking is its only
check. A length over 2^32 - 1 frames (more than a JS Float32Array holds) is refused at load.
A save streams the head and the blobs to the temp file (`vproj::save`, `safewrite::write_atomic_with`), so
`sori marker add` on that take also peaks at the file's size (765 MB; it was 1.5 GB building the whole file).

## Dependencies

| Crate | License | Why |
|---|---|---|
| `serde` | MIT OR Apache-2.0 | derive the JSON writing of the project structs |
| `serde_json` | MIT OR Apache-2.0 | the .vproj JSON head. Features: `preserve_order` (effect settings, master and characters are kept as JSON and must keep their key order to save the same bytes), `float_roundtrip` (numbers read back exactly, so they print as the JS wrote them) |
| `indexmap`, `equivalent`, `hashbrown`, `foldhash` | Apache-2.0 OR MIT; foldhash Zlib | pulled in by `preserve_order` |
| `itoa`, `zmij`, `memchr` | MIT OR Apache-2.0; zmij MIT; memchr Unlicense OR MIT | serde_json's own |
| `sha1_smol` | BSD-3-Clause | sha1 of each blob, as fileio names and checks them; no dependencies |
