'use strict';
// Files on disk for the modules the screen shares with the CLI (backup, script files) and for the screen's own
// commands. Node's fs by default (the CLI, tests, Sori's window while it has Node); the screen hands in its host's
// version with use() (a page without Node: Electron's preload now, Tauri later). Everything is async; bytes are
// Uint8Array; a missing file is null from stat. Errors keep Node's e.code (backup.tidy decides by it).
const path = require('path');

let impl = null;

function nodeDisk() {
  const fs = require('fs'), W = require('./safewrite');
  const fsp = fs.promises;
  return {
    readFile: (p) => fsp.readFile(p),
    readText: (p) => fsp.readFile(p, 'utf8'),
    // n bytes from `at` (fewer at the end of the file)
    async readRange(p, at, n) {
      const fh = await fsp.open(p, 'r');
      try {
        const b = new Uint8Array(n), { bytesRead } = await fh.read(b, 0, n, at);
        return b.subarray(0, bytesRead);
      } finally { await fh.close(); }
    },
    writeFile: (p, data) => fsp.writeFile(p, data),
    writeAtomic: (p, data) => W.writeAtomic(p, data),
    rename: (a, b) => fsp.rename(a, b),
    rm: (p, recursive = false) => fsp.rm(p, { force: true, recursive }),
    rmdir: (p) => fsp.rmdir(p),
    mkdir: (p) => fsp.mkdir(p, { recursive: true }).then(() => {}),
    // null when it is not there; any other failure (locked, no access) throws with its e.code
    stat: (p) => fsp.stat(p).then((s) => ({ size: s.size, mtimeMs: s.mtimeMs, dir: s.isDirectory() }),
      (e) => { if (e.code === 'ENOENT' || e.code === 'ENOTDIR') return null; throw e; }),
    readdir: (p) => fsp.readdir(p),
  };
}

const disk = () => impl || (impl = nodeDisk());
const use = (d) => { impl = d; };
// like fs.existsSync: false also when it cannot be checked
const exists = (p) => disk().stat(p).then((s) => s !== null, () => false);

// paths for a set of files written together: one Windows sees as already taken (case ignored) gets ' (2)', ' (3)'
// before its extension (이름이 겹치면 뒤에 (2))
function uniquePaths(paths) {
  const seen = new Set();
  return paths.map((p) => {
    const ext = path.extname(p), base = p.slice(0, p.length - ext.length);
    let out = p;
    for (let k = 2; seen.has(out.toLowerCase()); k++) out = `${base} (${k})${ext}`;
    seen.add(out.toLowerCase());
    return out;
  });
}

// the folders writing these files makes, deepest first, known before any is made (two mkdir at the same moment do not
// tell which one made a shared parent): an export that fails removes them again (the app and the CLI)
async function newFolders(paths) {
  const out = new Set();
  // a root that does not exist (a drive not there) is its own dirname: stop there, the write then fails
  const up = path.dirname;
  for (const f of paths) for (let d = up(f); !(await exists(d)) && d !== up(d); d = up(d)) out.add(d);
  return [...out].sort((x, y) => y.length - x.length);
}

// a file or folder name Windows takes as it is: no reserved characters, no dots or spaces at the end (Windows drops
// them, so '..' would be the parent folder), none of its device names (CON, NUL, COM1...: no folder can have one)
const DEVICE = /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i;
function safeName(s) {
  const n = s.replace(/[\\/:*?"<>|\x00-\x1f]/g, '_').trim().slice(0, 80).replace(/[. ]+$/, '');
  return DEVICE.test(n) ? '_' + n : n || '구간';
}

module.exports = { disk, use, exists, uniquePaths, newFolders, safeName };
