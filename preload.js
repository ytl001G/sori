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
  // 'drop': files dropped on the window as { paths, x, y } (client px); Tauri builds it from its own drop event
  on: (ch, f) => {
    if (ch !== 'drop') return void ipcRenderer.on(ch, (_e, ...a) => f(...a));
    document.addEventListener('drop', (e) => {
      const paths = [...e.dataTransfer.files].map((x) => webUtils.getPathForFile(x)).filter(Boolean);
      if (paths.length) f({ paths, x: e.clientX, y: e.clientY });
    });
  },
  zoom: (pct) => webFrame.setZoomFactor(pct / 100),
  zoomNow: () => webFrame.getZoomFactor(),
  args: process.argv,
  env: SMOKE ? { ...process.env } : {},
  platform: process.platform,
  disk: Object.fromEntries(DISK.map((op) => [op, (...a) => call(op, ...a)])),
  // smoke only: its steps run the CLI in a child process
  test: SMOKE ? {
    cli: (cwd, ...argv) => ipcRenderer.invoke('cli-run', cwd, ...argv),
    tmpdir: require('os').tmpdir(),
    packaged: __dirname.includes('.asar'),
  } : null,
});
