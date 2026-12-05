// A recording survives a crash: while it runs its sound also goes to <userData>/recording (core/recspool.js), and a
// start that finds that folder offers the sound as a new track (a new take of the current line in a script project).
const path = require('path');
const host = require('../host');
const E = require('../../core/edit');
const SCR = require('../../core/script');
const SP = require('../../core/recspool');
const { disk } = require('../../core/disk');
const engine = require('../../audio/engine');
const D = require('../dialogs');
const { T, curLine, setLine } = require('./core');
const { afterEdit } = require('./play');
const { newTake } = require('./script');
const { state, history, makeTrack, sr } = require('../../core/state');

const folder = async () => path.join(await host.invoke('user-data'), 'recording');
// after the mic opened; a stop that came before the folder is known starts nothing
async function start() {
  const r = engine.recording(), dir = await folder();
  if (r && engine.recording() === r) SP.start(dir, r, { sr: sr(), time: Date.now() });
}

function add(ch) {
  history.commit(null, '녹음 복구');
  const clip = E.makeClip(E.makeSource(ch), 0, '복구한 녹음'), l = curLine();
  const t = l ? newTake({ clips: [clip] }) : makeTrack({ name: '복구한 녹음', clips: [clip] });
  state.project.tracks = [...T(), t];
  state.sel.activeTrackId = t.id;
  if (l && !l.star) setLine(l.id, SCR.withStar(t.id));
  afterEdit();
}
// at start, after the autosave question: the sound of a recording the last run did not finish, and of those set
// aside (SP.aside) because their stop could not use them
async function recover() {
  const dir = await folder(), base = path.dirname(dir);
  const kept = (await disk().readdir(base)).filter((x) => /^recording-kept-\d+$/.test(x)).sort();
  let any = false;
  for (const d of [dir, ...kept.map((x) => path.join(base, x))]) any = (await recoverOne(d)) || any;
  return any;
}
async function recoverOne(dir) {
  const got = await SP.read(dir);
  if (got) {
    const sec = Math.round(got.ch[0].length / got.meta.sr), when = new Date(got.meta.time).toLocaleString('ko-KR');
    const v = await D.ask({ title: '녹음하다가 꺼진 소리가 있어요.', yes: 'keep',
      note: `${Math.floor(sec / 60)}분 ${sec % 60}초 길이예요 (${when}에 시작). 가져오면 새 트랙으로 들어가요. `
        + '지우면 되살릴 수 없어요.',
      buttons: [{ label: '지우기', value: 'drop' }, { label: '가져오기', value: 'keep', primary: true }] });
    // recorded at another rate than the project open now: same speed and pitch
    const same = got.meta.sr === sr();
    if (v === 'keep') add(same ? got.ch : await require('./edit').resampleCh(got.ch, got.meta.sr, sr()));
  }
  await SP.clear(dir);
  return !!got;
}

module.exports = { start, stop: SP.stop, clear: SP.clear, aside: SP.aside, recover };
