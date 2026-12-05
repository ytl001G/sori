// Tauri's window.soriHost: the same shape Electron's preload.js gives (docs/architecture.md "Host contract"), built
// on Tauri's invoke and events. src/main.rs runs it before the page, after window.__SORI_BOOT = { args, env, smoke,
// tmpdir }. Errors from Rust come as { message, code } and are thrown as an Error with that e.code. A block, not a
// function: its consts stay out of the page's scope.
{
  const BOOT = window.__SORI_BOOT;
  const T = () => window.__TAURI__;
  const call = (cmd, args, opts) => T().core.invoke(cmd, args, opts).catch((e) => {
    throw Object.assign(new Error((e && e.message) || String(e)), { code: e && e.code });
  });
  const invoke = (ch, ...args) => call('host_invoke', { ch, args });
  const send = (ch, ...args) => { call('host_send', { ch, args }).catch((e) => console.error(ch, e)); };
  // the exact bytes as the raw request body (a view must not carry its whole buffer); text as UTF-8
  const body = (d) => {
    if (typeof d === 'string') return new TextEncoder().encode(d);
    const v = ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength) : new Uint8Array(d);
    return v.byteLength === v.buffer.byteLength ? v : v.slice();
  };
  // header values are ASCII: the path goes percent-encoded
  const write = (cmd) => (p, d) => call(cmd, body(d), { headers: { 'sori-path': encodeURIComponent(p) } });
  const op = (name) => (...args) => call('disk_op', { op: name, args });
  // reads come as WebView2 shared buffers (src/shared.rs: the IPC body moved only 44-70 MB/s): copied out, released
  const waiting = new Map();
  let seq = 0;
  window.chrome.webview.addEventListener('sharedbufferreceived', (e) => {
    const { id } = e.additionalData, buf = e.getBuffer(), done = waiting.get(id);
    waiting.delete(id);
    const copy = new Uint8Array(buf).slice();
    window.chrome.webview.releaseBuffer(buf);
    if (done) done.res(copy);
  });
  const read = (args) => new Promise((res, rej) => {
    const id = ++seq;
    waiting.set(id, { res });
    call('disk_read_shared', { ...args, id }).then((posted) => {
      if (!posted) { waiting.delete(id); res(new Uint8Array(0)); }
    }, (e) => { waiting.delete(id); rej(e); });
  });
  let zoom = 1;

  if (BOOT.smoke) {
    // the run's progress in the terminal, like Electron's console-message ('step: ...' shows where a hang is)
    for (const k of ['log', 'warn', 'error']) {
      const f = console[k].bind(console);
      console[k] = (...a) => { f(...a); call('host_send', { ch: 'log', args: [a.map(String).join(' ')] }).catch(f); };
    }
  }

  window.soriHost = {
    invoke, send,
    on: (ch, f) => {
      if (ch !== 'drop') return void T().event.listen('sori:' + ch, (e) => f(...e.payload));
      // physical px in the webview -> client (CSS) px; devicePixelRatio holds the screen scale and the page zoom
      T().event.listen('tauri://drag-drop', ({ payload: { paths, position } }) => {
        const r = window.devicePixelRatio;
        if (paths && paths.length) f({ paths, x: position.x / r, y: position.y / r });
      });
    },
    zoom: (pct) => { zoom = pct / 100; invoke('zoom', zoom); },
    zoomNow: () => zoom,
    args: BOOT.args,
    env: BOOT.env,
    platform: 'win32',
    disk: {
      readFile: (p) => read({ path: p }),
      readRange: (p, at, n) => read({ path: p, at, n }),
      writeFile: write('disk_write_file'),
      writeAtomic: write('disk_write_atomic'),
      ...Object.fromEntries(['readText', 'rename', 'rm', 'rmdir', 'mkdir', 'stat', 'readdir'].map((n) => [n, op(n)])),
    },
    test: BOOT.smoke ? {
      cli: (cwd, ...argv) => invoke('cli-run', cwd, ...argv),
      tmpdir: BOOT.tmpdir,
      packaged: false,
    } : null,
  };
}
