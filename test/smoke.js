// End-to-end run inside the real renderer: `npm run smoke`. The steps live in test/smoke/<group>.js as
// [name, fn, when?] and run in this order on one app session (later steps build on earlier ones). kit.js holds the
// stubs and helpers. when: 'dev' = not in the installed app, 'shots' = only with SORI_SHOTS set.
const host = require('../src/ui/host');
const K = require('./smoke/kit');
const { disk } = require('../src/core/disk');

// SORI_PERF=<a copy of a .vproj>, SORI_DISK, SORI_FX60: only the speed steps (perf.js); SORI_FUZZ=<actions>: only
// random editing (fuzz.js)
const PERF = process.env.SORI_PERF || process.env.SORI_DISK || process.env.SORI_FX60;
const GROUPS = PERF ? ['perf'] : process.env.SORI_FUZZ ? ['fuzz']
  : ['edit', 'fx', 'voice', 'panels', 'files', 'script', 'longrec', 'cli', 'cliscript', 'view', 'find', 'history',
    'shots', 'layout'];
// by name, not by path, so the screen's bundle carries them
const STEPS = {
  edit: () => require('./smoke/edit'), fx: () => require('./smoke/fx'), voice: () => require('./smoke/voice'),
  panels: () => require('./smoke/panels'), files: () => require('./smoke/files'),
  script: () => require('./smoke/script'), longrec: () => require('./smoke/longrec'), cli: () => require('./smoke/cli'),
  cliscript: () => require('./smoke/cliscript'), view: () => require('./smoke/view'),
  find: () => require('./smoke/find'),
  history: () => require('./smoke/history'), shots: () => require('./smoke/shots'),
  layout: () => require('./smoke/layout'), perf: () => require('./smoke/perf'), fuzz: () => require('./smoke/fuzz'),
};

async function run() {
  await K.install();
  for (const g of GROUPS) {
    for (const [name, fn, when] of STEPS[g]()) {
      if ((when === 'dev' && K.packaged) || (when === 'shots' && !K.shots)) continue;
      await K.step(name, fn);
    }
  }
  await disk().rm(K.dir, true);
  K.log.push(...K.errors.map((e) => '  ! ' + e));
  host.send('smoke-done', K.errors.length === 0, K.log.join('\n'));
}

module.exports = { run };
