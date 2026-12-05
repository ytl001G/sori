'use strict';
// Builds what the screen loads into build/ (git-ignored): the renderer and worker bundles, the worklet file and the
// icons the screen names. npm start / smoke / dist run it first. npm packages stay outside the bundles (loaded from
// node_modules at run time): soundtouchjs and lamejs are LGPL and must stay replaceable files.
const fs = require('fs');
const path = require('path');
const esbuild = require('esbuild');

const root = __dirname, out = path.join(root, 'build');
const ICON_DIR = path.join(root, 'node_modules/@phosphor-icons/core/assets/regular');

function files(dir, exts, acc = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) files(p, exts, acc);
    else if (exts.includes(path.extname(e.name))) acc.push(p);
  }
  return acc;
}

// every quoted word in the screen's files that names a Phosphor icon (data-icon="x", dataset.icon = 'x', iconBtn('x'));
// a few extra words that happen to be icon names cost a few KB. A name built at run time would throw in icons.svg.
function icons() {
  const have = new Set(fs.readdirSync(ICON_DIR).map((f) => f.replace(/\.svg$/, '')));
  const names = new Set();
  for (const f of files(path.join(root, 'src/ui'), ['.html', '.js'])) {
    for (const m of fs.readFileSync(f, 'utf8').matchAll(/["']([a-z0-9-]+)["']/g)) if (have.has(m[1])) names.add(m[1]);
  }
  const map = {};
  for (const n of [...names].sort()) map[n] = fs.readFileSync(path.join(ICON_DIR, n + '.svg'), 'utf8');
  return map;
}

// Node modules the page never reaches (fallback branches for plain Node, run only in the CLI and tests)
const NODE_ONLY = ['os', 'url', 'worker_threads', 'child_process', 'crypto', 'net', 'electron'];
// the LGPL libraries stay their own files (build/lgpl/), loaded by <script> and importScripts
const LGPL = ['soundtouchjs', '@breezystack/lamejs'];
const common = {
  bundle: true, platform: 'browser', format: 'iife', target: 'chrome140', sourcemap: true, logLevel: 'warning',
  external: [...NODE_ONLY, ...LGPL], alias: { path: './src/ui/winpath.js' },
};

async function lgpl() {
  const dir = path.join(out, 'lgpl');
  fs.mkdirSync(dir, { recursive: true });
  // soundtouchjs ships as an ES module only: wrapped as is (not minified) so the file stays replaceable
  await esbuild.build({ entryPoints: [path.join(root, 'node_modules/soundtouchjs/dist/soundtouch.js')],
    outfile: path.join(dir, 'soundtouch.js'), bundle: true, format: 'iife', globalName: 'SoundTouchLib',
    platform: 'browser', target: 'chrome140', logLevel: 'warning' });
  fs.copyFileSync(path.join(root, 'node_modules/@breezystack/lamejs/dist/lamejs.iife.js'), path.join(dir, 'lamejs.js'));
}

// build/web/: the page with the relative paths it uses (src/ui/index.html -> ../../build/), for the Tauri shell,
// which embeds one folder in the exe (never the repo with node_modules; Tauri refuses a node_modules folder in it,
// so the font named in base.css moves to fonts/)
const FONT = 'node_modules/pretendard/dist/web/variable/woff2/PretendardVariable.woff2';
function stageWeb() {
  const web = path.join(out, 'web');
  fs.rmSync(web, { recursive: true, force: true });
  const copy = (from, to = from) => fs.cpSync(path.join(root, from), path.join(web, to), { recursive: true });
  copy('src/ui/index.html');
  copy('src/ui/styles');
  for (const f of ['app.js', 'worker.js', 'worklets.js', 'icons.json', 'lgpl']) copy('build/' + f);
  copy(FONT, 'fonts/PretendardVariable.woff2');
  const edit = (f, from, to) => {
    const p = path.join(web, f), text = fs.readFileSync(p, 'utf8');
    if (!text.includes(from)) throw new Error(`stageWeb: '${from}' not in ${f}`);
    fs.writeFileSync(p, text.replace(from, to));
  };
  edit('src/ui/styles/base.css', '../../../' + FONT, '../../../fonts/PretendardVariable.woff2');
  // Tauri's IPC is a fetch to its ipc protocol
  const csp = "default-src 'self' file:;";
  edit('src/ui/index.html', csp, csp + " connect-src 'self' http://ipc.localhost;");
}

// the Rust kernels (core/wasm.js): src-tauri/wasm built with cargo (wasm32 target) into build/sori.wasm
function wasm() {
  const cargo = path.join(process.env.USERPROFILE || '', '.cargo', 'bin', 'cargo');
  const r = require('child_process').spawnSync(fs.existsSync(cargo + '.exe') ? cargo : 'cargo',
    ['build', '-q', '-p', 'sori-wasm', '--release', '--target', 'wasm32-unknown-unknown'],
    { cwd: path.join(root, 'src-tauri'), stdio: 'inherit', windowsHide: true });
  if (r.status !== 0) {
    throw new Error('cargo could not build src-tauri/wasm (needs: rustup target add wasm32-unknown-unknown)');
  }
  fs.copyFileSync(path.join(root, 'src-tauri/target/wasm32-unknown-unknown/release/sori_wasm.wasm'),
    path.join(out, 'sori.wasm'));
}

async function main() {
  fs.mkdirSync(out, { recursive: true });
  wasm();
  if (process.argv.includes('--wasm')) return; // npm test: only the module the tests load
  fs.writeFileSync(path.join(out, 'icons.json'), JSON.stringify(icons()));
  fs.copyFileSync(path.join(root, 'src/audio/worklets.js'), path.join(out, 'worklets.js'));
  await lgpl();
  // the screen: process.* comes from the host (preload.js)
  await esbuild.build({ ...common, entryPoints: { app: 'src/ui/app.js' }, outdir: out, loader: { '.wasm': 'binary' },
    alias: { ...common.alias, fs: './src/ui/nofs.js' },
    define: { 'process.env': 'globalThis.soriHost.env', 'process.argv': 'globalThis.soriHost.args',
      'process.platform': '"win32"' },
    banner: { js: 'globalThis.SORI_BUILD = document.currentScript.src;' } });
  await esbuild.build({ ...common, entryPoints: { worker: 'src/core/worker.js' }, outdir: out,
    loader: { '.wasm': 'binary' },
    external: [...common.external, 'fs'], define: { 'process.env': '{}' },
    banner: { js: 'globalThis.SORI_BUNDLED = true;' } });
  stageWeb();
}

main().catch((e) => { console.error(e.message); process.exit(1); });
