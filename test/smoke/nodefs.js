// fs for the smoke steps in a page without Node: each *Sync call runs in Electron's main process (preload.js,
// sync IPC). bundle.js puts it in place of 'fs' in the screen's bundle; the app's own code never calls fs there.
const T = () => globalThis.soriHost.test;
const sync = (op) => (...a) => T().fsSync(op, ...a);
const OPS = ['writeFileSync', 'readFileSync', 'existsSync', 'readdirSync', 'mkdirSync', 'mkdtempSync', 'rmSync',
  'utimesSync', 'copyFileSync'];
module.exports = Object.fromEntries(OPS.map((op) => [op, sync(op)]));
module.exports.statSync = (...a) => {
  const s = T().fsSync('statSync', ...a);
  return { ...s, isDirectory: () => s.dir, isFile: () => !s.dir };
};
