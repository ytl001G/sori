// Writing a file so a crash, power loss or failure never leaves it half written or zeroed (audit 2026-11-08): the
// data goes to a temp file of its own (two writes to one path never share it), is flushed to disk (fsync), then is
// renamed over the target; a failure removes the temp and throws. Plain Node: the app (save, autosave, backups,
// export) and the CLI use it.
const fs = require('fs');
const path = require('path');

let n = 0;
const tmpOf = (file) => { dropStale(path.dirname(file)); return `${file}.${process.pid}.${++n}.tmp`; };
// a write killed midway (a crash, power loss) leaves its temp <file>.<pid>.<n>.tmp, up to the file's full size: the
// first write into a folder in a run removes those of processes no longer running (not this one's, nor a CLI's
// still writing). Once per folder per run: the killed writes were earlier runs. Only temps of the files Sori writes
// this way (a user's own `notes.2024.11.tmp` in the folder stays)
const cleaned = new Set();
const STALE = /\.(?:vproj|snd|json|wav|mp3|part)\.(\d+)\.\d+\.tmp$/i;
const running = (pid) => {
  if (pid === process.pid) return true;
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } // EPERM: alive, not ours
};
function dropStale(dir) {
  if (cleaned.has(dir)) return;
  cleaned.add(dir);
  let names = [];
  try { names = fs.readdirSync(dir); } catch { return; } // not there yet
  for (const f of names) {
    const m = STALE.exec(f);
    if (m && !running(+m[1])) try { fs.rmSync(path.join(dir, f), { force: true }); } catch { /* next run */ }
  }
}
// Windows refuses a rename for a moment while another write replaces the same file or a scanner holds it: retry briefly
const BUSY = new Set(['EPERM', 'EBUSY', 'EACCES']);
async function renameRetry(a, b) {
  for (let i = 0; ; i++) {
    try { return await fs.promises.rename(a, b); } catch (e) {
      if (!BUSY.has(e.code) || i >= 8) throw e;
      await new Promise((r) => setTimeout(r, 15 * (i + 1)));
    }
  }
}

async function writeAtomic(file, data) {
  const tmp = tmpOf(file);
  try {
    const fh = await fs.promises.open(tmp, 'w');
    try {
      await fh.writeFile(data);
      await fh.sync();
    } finally { await fh.close(); }
    await renameRetry(tmp, file);
  } catch (e) {
    await fs.promises.rm(tmp, { force: true }).catch(() => {});
    throw e;
  }
}
function writeAtomicSync(file, data) {
  const tmp = tmpOf(file);
  try {
    const fd = fs.openSync(tmp, 'w');
    try {
      fs.writeFileSync(fd, data);
      fs.fsyncSync(fd);
    } finally { fs.closeSync(fd); }
    fs.renameSync(tmp, file);
  } catch (e) {
    try { fs.rmSync(tmp, { force: true }); } catch { /* the first error is the one to report */ }
    throw e;
  }
}
module.exports = { writeAtomic, writeAtomicSync };
