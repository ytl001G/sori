'use strict';
// The one place the screen talks to its host (Electron now, Tauri later): windows, dialogs, app paths, messages from
// the main process. Callers use host.invoke(...) at call time, so a run can swap host.invoke (live --path, smoke).
const { ipcRenderer, webFrame, webUtils } = require('electron');

const handlers = Object.create(null);
function on(ch, f) {
  if (!handlers[ch]) {
    handlers[ch] = [];
    ipcRenderer.on(ch, (_e, ...a) => emit(ch, ...a));
  }
  handlers[ch].push(f);
}
// also used by smoke to play a message from main (a .vproj double-clicked while Sori runs)
function emit(ch, ...a) { for (const f of handlers[ch] || []) f(...a); }

module.exports = {
  invoke: (ch, ...a) => ipcRenderer.invoke(ch, ...a),
  send: (ch, ...a) => ipcRenderer.send(ch, ...a),
  on, emit,
  zoom: (pct) => webFrame.setZoomFactor(pct / 100),
  pathOf: (file) => webUtils.getPathForFile(file),
  args: process.argv,
  // the app folder (an .asar when installed): the page is <root>/src/ui/index.html
  root: require('url').fileURLToPath(new URL('../../', location.href)),
};
