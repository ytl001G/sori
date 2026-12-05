// The page has no Node (contextIsolation): this hands it window.soriHost, the only door to Electron and the disk.
// src/ui/host.js wraps it; Tauri will hand in the same shape from Rust. Errors from main keep their e.code.
const { contextBridge, ipcRenderer, webFrame, webUtils } = require('electron');

const unwrap = (r) => {
  if (r && r.error) throw Object.assign(new Error(r.error.message), { code: r.error.code });
  return r && r.value;
};
const call = async (op, ...a) => unwrap(await ipcRenderer.invoke('disk', op, ...a));
const DISK = ['readFile', 'readText', 'readRange', 'writeFile', 'writeAtomic', 'rename', 'rm', 'rmdir', 'mkdir',
  'stat', 'readdir'];
const SMOKE = process.argv.includes('--smoke');

contextBridge.exposeInMainWorld('soriHost', {
  invoke: (ch, ...a) => ipcRenderer.invoke(ch, ...a),
  send: (ch, ...a) => ipcRenderer.send(ch, ...a),
  on: (ch, f) => { ipcRenderer.on(ch, (_e, ...a) => f(...a)); },
  zoom: (pct) => webFrame.setZoomFactor(pct / 100),
  zoomNow: () => webFrame.getZoomFactor(),
  pathOf: (file) => webUtils.getPathForFile(file),
  args: process.argv,
  env: SMOKE ? { ...process.env } : {},
  platform: process.platform,
  disk: Object.fromEntries(DISK.map((op) => [op, (...a) => call(op, ...a)])),
  // smoke only: its steps check files the plain Node way (fs.*Sync) and run the CLI in a child process
  test: SMOKE ? {
    fsSync: (op, ...a) => unwrap(ipcRenderer.sendSync('fs-sync', op, ...a)),
    cli: (cwd, ...argv) => ipcRenderer.invoke('cli-run', cwd, ...argv),
    tmpdir: require('os').tmpdir(),
  } : null,
});
