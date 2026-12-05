'use strict';
// The one place the screen talks to its host: windows, dialogs, app paths, messages from the main process, the disk.
// The host hands in window.soriHost (Electron: preload.js; Tauri later, same shape). Callers use host.invoke(...) at
// call time, so a run can swap host.invoke (live --path, smoke).
const H = globalThis.soriHost;

const handlers = Object.create(null);
function on(ch, f) {
  if (!handlers[ch]) {
    handlers[ch] = [];
    H.on(ch, (...a) => emit(ch, ...a));
  }
  handlers[ch].push(f);
}
// also used by smoke to play a message from main (a .vproj double-clicked while Sori runs)
function emit(ch, ...a) { for (const f of handlers[ch] || []) f(...a); }

// file:///C:/a%20b/ -> C:\a b\ (the page is <root>/src/ui/index.html; an .asar when installed)
const fromUrl = (u) => decodeURIComponent(new URL(u).pathname).replace(/^\/([a-zA-Z]:)/, '$1').replace(/\//g, '\\');

module.exports = {
  invoke: (ch, ...a) => H.invoke(ch, ...a),
  send: (ch, ...a) => H.send(ch, ...a),
  on, emit,
  zoom: (pct) => H.zoom(pct),
  zoomNow: () => H.zoomNow(),
  pathOf: (file) => H.pathOf(file),
  args: H.args,
  disk: H.disk,
  test: H.test,
  root: fromUrl(new URL('../../', location.href)),
};
