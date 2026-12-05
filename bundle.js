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

async function main() {
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, 'icons.json'), JSON.stringify(icons()));
  fs.copyFileSync(path.join(root, 'src/audio/worklets.js'), path.join(out, 'worklets.js'));
  await esbuild.build({
    entryPoints: { app: 'src/ui/app.js', worker: 'src/core/worker.js' },
    outdir: out, bundle: true, platform: 'node', format: 'cjs', target: 'chrome140',
    packages: 'external', external: ['electron'], sourcemap: true, logLevel: 'warning',
  });
}

main().catch((e) => { console.error(e.message); process.exit(1); });
