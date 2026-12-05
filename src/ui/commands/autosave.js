// 자동 저장 (userData/autosave.vproj + .json, its sound in userData/autosave/pool) and the toast for a write that keeps
// failing. Recovery asks in files.js, as it opens a project.
const path = require('path');
const host = require('../host');
const { disk } = require('../../core/disk');
const IO = require('../../core/fileio');
const BK = require('../../core/backup');
const D = require('../dialogs');
const { named } = require('../tips');
const { state } = require('../../core/state');

// autosave/backup failures: one Korean toast per failure streak
const failing = new Set();
function writeCause(e) {
  if (e && e.code === 'ENOSPC') return '디스크 공간이 부족해요. 필요 없는 파일을 지워 공간을 비워 주세요';
  if (e && ['EBUSY', 'EPERM', 'EACCES'].includes(e.code)) {
    return '다른 프로그램이 파일을 쓰는 중이거나 권한이 없어요. 잠시 뒤 다시 되는지 보고, 안 되면 '
      + named('save', '저장') + '해 두세요';
  }
  return `알 수 없는 문제예요. ${named('save', '저장')}해 두세요`;
}
function writeFailed(what, e) {
  if (failing.has(what)) return;
  failing.add(what);
  D.toast(`${what}: ${writeCause(e)}`, 'error');
}
const writeOk = (what) => failing.delete(what);

let userData = null;
async function autosavePaths() {
  if (!userData) userData = await host.invoke('user-data');
  return { data: path.join(userData, 'autosave.vproj'), meta: path.join(userData, 'autosave.json'),
    dir: path.join(userData, 'autosave') };
}
// the project without its sound; each sound goes to the autosave folder once (core/backup.js writeAutosave). The
// folder stays while the app runs (the next autosave writes only new takes); a normal close empties it (main.js).
// One at a time; a save that cleaned the project during the write removes the files again
let autosaving = null;
async function autosave() {
  if (autosaving || !state.dirty || state.recording) return false;
  autosaving = (async () => {
    const f = await autosavePaths(), proj = state.project, filePath = state.filePath;
    try {
      await BK.writeAutosave(f.data, f.dir, IO.saveThin(proj));
      // saved under another name meanwhile: the new path (this project's sound must not go back to the old file)
      const now = state.project === proj ? state.filePath : filePath;
      await disk().writeAtomic(f.meta, JSON.stringify({ filePath: now, time: Date.now() }));
      writeOk('자동 저장하지 못했어요');
    } catch (e) { writeFailed('자동 저장하지 못했어요', e); return false; } // the next interval tries again
    // saved meanwhile, or another project opened (its path must never go with this one's sound): no autosave
    if (!state.dirty || state.project !== proj) await clearAutosave();
    return true;
  })();
  try { return await autosaving; } finally { autosaving = null; }
}
async function clearAutosave() {
  const f = await autosavePaths();
  for (const p of [f.data, f.meta]) await disk().rm(p).catch(() => {});
}

// a save that leaves the autosave in place (recording, an edit during the write): its meta names the file just saved
async function retarget(p) {
  const f = await autosavePaths();
  try {
    const meta = JSON.parse(await disk().readText(f.meta));
    await disk().writeAtomic(f.meta, JSON.stringify({ ...meta, filePath: p }));
  } catch { /* no autosave yet: the next one takes state.filePath */ }
}

module.exports = { autosavePaths, autosave, clearAutosave, retarget, writeFailed, writeOk };
