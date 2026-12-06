// licenses/rust-crates.txt and licenses/npm-packages.txt: the license texts of every crate compiled into the Tauri app (sori-app.exe), from the
// crates themselves (cargo's registry). `node src-tauri/notices.js` writes it, `--check` fails when it is out of date
// (npm test runs that, so a dependency change cannot ship without its notice).
// Each distinct text is printed once with the crates that ship it. Crates that ship no license file get the same
// license's text from another crate, with their own authors (FALLBACK).
const fs = require('fs'), path = require('path'), { execFileSync } = require('child_process');

const here = __dirname, out = path.join(here, '..', 'licenses', 'rust-crates.txt');
const cargo = path.join(process.env.USERPROFILE || '', '.cargo', 'bin', 'cargo');
const meta = JSON.parse(execFileSync(fs.existsSync(cargo + '.exe') ? cargo : 'cargo', ['metadata', '-q',
  '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc', '--locked', '--offline'],
{ cwd: here, maxBuffer: 1 << 28, windowsHide: true }));

// crate -> another crate whose file holds the same license's text (these ship none; alloc-no-stdlib has the same
// authors), or a file in licenses/ (webview2-rs: the LICENSE of the crates' own repository)
const FALLBACK = { 'alloc-stdlib': 'alloc-no-stdlib', selectors: 'cssparser', 'webview2-com': 'webview2-rs-MIT.txt',
  'webview2-com-macros': 'webview2-rs-MIT.txt', 'webview2-com-sys': 'webview2-rs-MIT.txt' };
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense)/i;

const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const ours = new Set(meta.workspace_members);
// the normal (not build, not dev) dependencies of sori-app, all the way down
const used = new Set();
(function walk(id) {
  for (const d of nodes.get(id).deps) {
    if (!d.dep_kinds.some((k) => k.kind === null) || used.has(d.pkg)) continue;
    used.add(d.pkg);
    walk(d.pkg);
  }
})(meta.packages.find((p) => p.name === 'sori-app').id);
const crates = [...used].map((id) => byId.get(id)).filter((p) => !ours.has(p.id))
  .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

const filesOf = (p) => {
  const dir = path.dirname(p.manifest_path);
  return fs.readdirSync(dir).filter((f) => LICENSE_FILE.test(f) && fs.statSync(path.join(dir, f)).isFile()).sort()
    .map((f) => fs.readFileSync(path.join(dir, f), 'utf8').replace(/\r\n/g, '\n').trim());
};
const anyByName = (name) => crates.find((p) => p.name === name) || meta.packages.find((p) => p.name === name);
const groups = new Map(); // text -> [crate labels]
const missing = [];
for (const p of crates) {
  let texts = filesOf(p), label = `${p.name} ${p.version} (${p.license})`;
  if (!texts.length) {
    const f = FALLBACK[p.name] || '', file = f.endsWith('.txt') && path.join(out, '..', f);
    const from = !file && f && anyByName(f);
    texts = file ? [fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n').trim()] : from ? filesOf(from) : [];
    if (!texts.length) { missing.push(p.name); continue; }
    label += ` — ships no license file: the ${p.license} text below (from ${from ? from.name : 'licenses/' + f}); `
      + 'authors: ' + (p.authors.join(', ') || 'see ' + (p.repository || 'crates.io'));
  }
  for (const t of texts) groups.set(t, [...(groups.get(t) || []), label]);
}
if (missing.length) {
  console.error('no license text for: ' + missing.join(', ') + ' (add it to FALLBACK in src-tauri/notices.js)');
  process.exit(1);
}

const head = `Rust crates compiled into Sori's app (sori-app.exe), ${crates.length} crates, made by src-tauri/notices.js from
the crates' own files. Crates offered under several licenses are used under any one of them; each text below is
printed once, under the crates that ship it. Source: each crate's page on https://crates.io (name and version).
`;
const body = [...groups].map(([t, who]) => `${'='.repeat(100)}\n${who.join('\n')}\n${'-'.repeat(100)}\n${t}\n`);

// licenses/npm-packages.txt: the npm packages built into the page (build/app.js, build/worker.js, the icons and the
// font inside the exe; lamejs and soundtouchjs as their own files in lgpl\), with their own license files. worker-f
// ships none: licenses/worker-f-MIT.txt
const NPM = ['@breezystack/lamejs', 'soundtouchjs', 'read-excel-file', 'fflate', 'saxen', 'unzipper-esm', 'graceful-fs',
  'node-int64', '@phosphor-icons/core', 'pretendard'];
const npmOut = path.join(out, '..', 'npm-packages.txt');
const npm = NPM.map((name) => {
  const dir = path.join(here, '..', 'node_modules', name), pkg = JSON.parse(fs.readFileSync(path.join(dir, 'package.json')));
  const files = ['', 'dist'].flatMap((sub) => (fs.existsSync(path.join(dir, sub)) ? fs.readdirSync(path.join(dir, sub))
    .filter((f) => LICENSE_FILE.test(f)).map((f) => path.join(sub, f)) : []));
  if (!files.length) { console.error('no license file in node_modules/' + name); process.exit(1); }
  return files.map((f) => `${'='.repeat(100)}\n${name} ${pkg.version} (${pkg.license}): ${f.replace(/\\/g, '/')}\n`
    + `${'-'.repeat(100)}\n${fs.readFileSync(path.join(dir, f), 'utf8').replace(/\r\n/g, '\n').trim()}\n`).join('\n');
});
const outputs = [
  [out, head + '\n' + body.join('\n'), `${crates.length} crates, ${groups.size} texts`],
  [npmOut, `npm packages built into Sori's page, made by src-tauri/notices.js from each package's own files.\n\n`
    + npm.join('\n'), `${NPM.length} packages`],
];
for (const [file, text, what] of outputs) {
  const rel = 'licenses/' + path.basename(file);
  if (!process.argv.includes('--check')) { fs.writeFileSync(file, text); console.log(`${rel}: ${what}`); continue; }
  if ((fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '') !== text) {
    console.error(`${rel} is out of date: run node src-tauri/notices.js`);
    process.exit(1);
  }
  console.log(`${rel} ok (${what})`);
}
