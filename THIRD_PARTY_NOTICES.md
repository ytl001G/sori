# Third-party notices

Sori itself is under the MIT License (`LICENSE`). It ships these libraries unmodified, each under its own license.
Most license texts come with each package (`node_modules/<package>/`, inside the installed app's `resources/app.asar`);
the ones a package does not ship are in `licenses/` (also inside `app.asar`): the LGPL-3.0 and GPL-3.0 texts for lamejs,
whose own LICENSE file is only the LAME FAQ, the MIT text of worker-f, and the texts of the Rust crates compiled
into `build/sori.wasm` (inside `build/app.js` and `build/worker.js`): sha1_smol's BSD-3-Clause and the FFT crates' MIT
(those offered under MIT or Apache-2.0 are used under MIT).

| Library | Used for | License | Copyright | Source |
|---|---|---|---|---|
| @breezystack/lamejs 1.2.7 | MP3 export | LGPL-3.0 (`licenses/LGPL-3.0.txt`, `licenses/GPL-3.0.txt`) | Alex Zhukov and contributors (a fork of zhuker/lamejs, based on LAME) | https://github.com/shijinyu/lamejs |
| soundtouchjs 0.3.0 | tempo and pitch changes | LGPL-2.1 | Steve 'Cutter' Blades and contributors (a port of SoundTouch by Olli Parviainen) | https://github.com/cutterbl/SoundTouchJS |
| sha1_smol 1.0.1 (Rust, compiled to WebAssembly) | blob and backup hashes in the screen | BSD-3-Clause (`licenses/sha1_smol-BSD-3-Clause.txt`) | Copyright (c) 2018, the respective contributors (Armin Ronacher, Koka El Kiwi) | https://github.com/mitsuhiko/sha1-smol |
| realfft 3.5.1 (Rust, compiled to WebAssembly) | spectrum, noise reduction (real-input transforms) | MIT (`licenses/realfft-MIT.txt`) | Copyright (c) 2020 Henrik Enquist and RealFFT contributors | https://github.com/HEnquist/realfft |
| rustfft 6.4.1 (Rust, compiled to WebAssembly) | used by realfft (the transforms) | MIT OR Apache-2.0, used under MIT (`licenses/rustfft-MIT.txt`) | Copyright (c) 2015 The RustFFT Developers | https://github.com/ejmahler/RustFFT |
| strength_reduce 0.2.4, transpose 0.2.3 (Rust, compiled to WebAssembly) | used by rustfft | MIT OR Apache-2.0, used under MIT (`licenses/strength_reduce-MIT.txt`, `licenses/transpose-MIT.txt`) | Copyright (c) 2015 The RustFFT Developers; Copyright (c) 2022 The transpose Developers | https://github.com/ejmahler/strength_reduce, https://github.com/ejmahler/transpose |
| primal-check 0.3.4 (Rust, compiled to WebAssembly) | used by rustfft | MIT OR Apache-2.0, used under MIT (`licenses/primal-check-MIT.txt`) | Copyright (c) 2014 Huon Wilson | https://github.com/huonw/primal |
| num-complex 0.4.6, num-traits 0.2.19, num-integer 0.1.47 (Rust, compiled to WebAssembly) | used by rustfft and realfft | MIT OR Apache-2.0, used under MIT (`licenses/num-complex-MIT.txt`, `licenses/num-traits-MIT.txt`, `licenses/num-integer-MIT.txt`) | Copyright (c) 2014 The Rust Project Developers | https://github.com/rust-num |
| read-excel-file 9.3.14 | reading .xlsx scripts | MIT | Copyright (c) 2018 gitlab.com/catamphetamine | https://gitlab.com/catamphetamine/read-excel-file |
| fflate 0.8.3 | used by read-excel-file (unzip .xlsx) | MIT | Copyright (c) 2026 Arjun Barrett | https://github.com/101arrowz/fflate |
| saxen 11.2.0 | used by read-excel-file (XML) | MIT | Copyright (c) 2012 Vopilovskii Konstantin, (c) 2017-present Nico Rehwaldt | https://github.com/nikku/saxen |
| unzipper-esm 0.13.3 | used by read-excel-file (unzip) | MIT | Copyright (c) 2012 - 2013 Near Infinity Corporation | https://github.com/catamphetamine/node-unzipper |
| worker-f 0.1.21 | used by read-excel-file | MIT (`licenses/worker-f-MIT.txt`) | catamphetamine | https://gitlab.com/catamphetamine/worker-f |
| graceful-fs 4.2.11 | used by unzipper-esm | ISC | Copyright (c) 2011-2022 Isaac Z. Schlueter, Ben Noordhuis, and Contributors | https://github.com/isaacs/node-graceful-fs |
| node-int64 0.4.0 | used by unzipper-esm | MIT | Copyright (c) 2014 Robert Kieffer | https://github.com/broofa/node-int64 |
| @phosphor-icons/core 2.1.1 | icons | MIT | Copyright (c) 2023 Phosphor Icons | https://github.com/phosphor-icons/phosphor-core |
| Pretendard 1.3.9 | UI font | SIL Open Font License 1.1 (`node_modules/pretendard/dist/LICENSE.txt`) | Copyright (c) 2021, Kil Hyung-jin | https://github.com/orioncactus/pretendard |
| fdlibm (e_pow.c, as in V8's ieee754.cc) | `src-tauri/cli/src/pow.rs`: dB to gain with the same bits as the JS app | permissive notice kept in the file ("Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved") | Copyright (C) 2004 by Sun Microsystems, Inc. | https://www.netlib.org/fdlibm/ |
| Electron | the app shell | MIT (Chromium and others: `LICENSES.chromium.html` next to `Sori.exe`) | GitHub Inc. and contributors | https://github.com/electron/electron |
| Tauri 2.13 (tauri, tauri-runtime-wry, tauri-utils, wry, tao) | the Tauri shell (`src-tauri/`, not released yet) | MIT OR Apache-2.0 (tao: Apache-2.0) | The Tauri Programme within The Commons Conservancy | https://github.com/tauri-apps/tauri |
| tauri-plugin-dialog 2.9, tauri-plugin-single-instance 2.5 | Tauri shell: file dialogs, one window per user | MIT OR Apache-2.0 | The Tauri Programme within The Commons Conservancy | https://github.com/tauri-apps/plugins-workspace |
| webview2-com 0.39, windows 0.62 | Tauri shell: WebView2 settings (mic permission, crashed page), the live pipe's flush | MIT OR Apache-2.0 | webview2-com: Bill Avery and contributors; windows: Copyright (c) Microsoft Corporation | https://github.com/wravery/webview2-rs, https://github.com/microsoft/windows-rs |
| tokio 1.54 | Tauri shell: the live pipe, the CLI child in smoke runs | MIT | Copyright (c) Tokio Contributors | https://github.com/tokio-rs/tokio |
| serde, serde_json, getrandom | Tauri shell: messages to the page, the live pipe's random name | MIT OR Apache-2.0 | serde: Erick Tryzelaar, David Tolnay; getrandom: The Rand Project Developers | https://github.com/serde-rs, https://github.com/rust-random/getrandom |
| Other crates in the Tauri build (`cargo tree -p sori-app -e normal` in `src-tauri/`) | used by the crates above | mostly MIT OR Apache-2.0; also MPL-2.0 (cssparser, selectors, dtoa-short, option-ext: unmodified, source at crates.io), Unicode-3.0 (icu_*, zerovec and friends), Zlib (foldhash), BSD-3-Clause (brotli-decompressor, alloc-no-stdlib, sha1_smol) | their authors (each crate's license file) | https://crates.io |

## LGPL libraries (lamejs, soundtouchjs)

They are used as separate, unmodified JavaScript files, loaded at run time. You may replace them with your own
build of the same library: in a source checkout, change the package in `node_modules/`; in the installed app, unpack
`resources/app.asar` (`npx @electron/asar extract app.asar app`), replace the file under `node_modules/`, and pack it
again. Their source code is at the links above.
