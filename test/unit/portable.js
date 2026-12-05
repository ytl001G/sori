// Stand-ins for Node modules the screen cannot use in a page without Node: sha1 (WebAssembly), xlsx, path.
const crypto = require('crypto');
const SH = require('../../src/core/sha1');
const { assert, t } = require('./helpers');

const node = (b) => crypto.createHash('sha1').update(b).digest('hex');

// the screen's sha1 (WebAssembly, built by `node bundle.js --wasm`, which npm test runs first)
t('sha1: the WebAssembly hasher equals Node crypto at every padding edge, at once and in uneven steps', async () => {
  await SH.load(require('fs').readFileSync(require('path').join(__dirname, '../../build/sha1.wasm')));
  let seed = 7;
  const rnd = () => (seed = (seed * 1103515245 + 12345) >>> 0) >>> 24;
  // 55/56/63/64/65 bytes cross the padding edges; 200003 is several blocks and not a whole one
  for (const n of [0, 1, 3, 55, 56, 57, 63, 64, 65, 119, 120, 128, 1000, 200003]) {
    const b = Uint8Array.from({ length: n }, rnd);
    assert.strictEqual(SH.wasmHasher().update(b).digest(), node(b), `${n} bytes at once`);
    const h = SH.wasmHasher();
    for (let at = 0, step = 1; at < n; at += step, step = (step * 7 + 3) % 97 + 1) h.update(b.subarray(at, at + step));
    assert.strictEqual(h.digest(), node(b), `${n} bytes in steps`);
  }
  assert.strictEqual(SH.wasmHasher().update('보컬1 트랙 1').digest(), node('보컬1 트랙 1'), 'a string as UTF-8');
  // more than one 4 MB step, and two hashers open at once (an idle blob hash and a backup group name)
  const big = Uint8Array.from({ length: (1 << 22) * 2 + 77 }, rnd), a = SH.wasmHasher(), b = SH.wasmHasher();
  a.update(big.subarray(0, 5)); b.update('그룹'); a.update(big.subarray(5));
  assert.strictEqual(a.digest(), node(big), 'several steps'); assert.strictEqual(b.digest(), node('그룹'), 'second');
});

// a stored (uncompressed) zip: enough for a one-sheet .xlsx made here (no binary fixture in the repo)
function zip(files) {
  const zlib = require('zlib'), parts = [], dir = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text), n = Buffer.from(name), crc = zlib.crc32(data);
    const h = Buffer.alloc(30), c = Buffer.alloc(46);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt32LE(crc, 14);
    h.writeUInt32LE(data.length, 18); h.writeUInt32LE(data.length, 22); h.writeUInt16LE(n.length, 26);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt32LE(crc, 16);
    c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(n.length, 28);
    c.writeUInt32LE(at, 42);
    parts.push(h, n, data); dir.push(c, n); at += 30 + n.length + data.length;
  }
  const cd = Buffer.concat(dir), e = Buffer.alloc(22);
  e.writeUInt32LE(0x06054b50, 0); e.writeUInt16LE(dir.length / 2, 8); e.writeUInt16LE(dir.length / 2, 10);
  e.writeUInt32LE(cd.length, 12); e.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, cd, e]);
}
const NS = 'http://schemas.openxmlformats.org/';
const rel = (type, target) => `<?xml version="1.0"?><Relationships xmlns="${NS}package/2006/relationships">`
  + `<Relationship Id="rId1" Type="${NS}officeDocument/2006/relationships/${type}" Target="${target}"/>`
  + '</Relationships>';
function xlsx(rows) {
  const cell = (r, c, v) => `<c r="${'ABC'[c]}${r}" t="inlineStr"><is><t>${v}</t></is></c>`;
  const data = rows.map((r, i) => `<row r="${i + 1}">${r.map((v, c) => cell(i + 1, c, v)).join('')}</row>`).join('');
  const type = (part, kind) => `<Override PartName="/xl/${part}" ContentType="application/`
    + `vnd.openxmlformats-officedocument.spreadsheetml.${kind}+xml"/>`;
  return zip({
    '[Content_Types].xml': `<?xml version="1.0"?><Types xmlns="${NS}package/2006/content-types">`
      + '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
      + '<Default Extension="xml" ContentType="application/xml"/>'
      + type('workbook.xml', 'sheet.main') + type('worksheets/sheet1.xml', 'worksheet') + '</Types>',
    '_rels/.rels': rel('officeDocument', 'xl/workbook.xml'),
    'xl/workbook.xml': `<?xml version="1.0"?><workbook xmlns="${NS}spreadsheetml/2006/main" `
      + `xmlns:r="${NS}officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/>`
      + '</sheets></workbook>',
    'xl/_rels/workbook.xml.rels': rel('worksheet', 'worksheets/sheet1.xml'),
    'xl/worksheets/sheet1.xml': `<?xml version="1.0"?><worksheet xmlns="${NS}spreadsheetml/2006/main"><sheetData>`
      + data + '</sheetData></worksheet>',
  });
}
t('script file: an .xlsx read from its bytes gives the lines, as the file-path reader did', async () => {
  const fs = require('fs'), path = require('path'), { cliDir } = require('./helpers');
  const { readScript } = require('../../src/core/scriptfile'), SC = require('../../src/core/script');
  const rows = [['캐릭터', '대사'], ['캐릭터A', '안녕하세요'], ['캐릭터B', '반가워요']];
  fs.mkdirSync(cliDir, { recursive: true });
  const file = path.join(cliDir, '대본.xlsx');
  fs.writeFileSync(file, xlsx(rows));
  const want = SC.fromTable(await require('read-excel-file/node').readSheet(file));
  const noIds = (x) => JSON.stringify(x, (k, v) => (k === 'id' ? undefined : v)); // ids are new each read
  assert.strictEqual(noIds(await readScript(file)), noIds(want));
  assert(want.lines.length === 2, 'two lines: ' + JSON.stringify(want));
});

t('winpath: join, dirname, basename, extname, isAbsolute, resolve as Node path.win32 on the paths Sori sees', () => {
  const W = require('path').win32, P = require('../../src/ui/winpath');
  const paths = ['C:\\a\\b\\보컬1.wav', 'C:/a/b/c.vproj', 'C:\\', 'C:\\a\\', 'D:\\x\\..\\y\\.\\z.mp3', 'c:\\Users',
    '\\\\server\\share\\dir\\f.wav', '\\\\server\\share', 'C:\\a\\.hidden', 'C:\\a\\b.', 'C:\\a\\b.tar.gz',
    'C:\\a\\\\b\\\\', 'a\\b', '..\\a', 'tone.wav', '', '.'];
  for (const p of paths) {
    for (const f of ['dirname', 'basename', 'extname', 'isAbsolute', 'normalize']) {
      assert.strictEqual(P[f](p), W[f](p), `${f}(${JSON.stringify(p)})`);
    }
    assert.strictEqual(P.basename(p, '.wav'), W.basename(p, '.wav'), `basename(${JSON.stringify(p)}, .wav)`);
  }
  const joins = [['C:\\a', 'b', 'c.wav'], ['C:\\a\\', '\\b'], ['C:\\a', '..', 'b'], ['C:\\a', 'b\\'], ['C:/a', 'b/c'],
    ['\\\\server\\share', 'x'], ['a', '..', '..', 'b'], ['C:\\a', ''], ['C:\\a', '캐릭터A', '캐릭터A-001.wav']];
  for (const j of joins) assert.strictEqual(P.join(...j), W.join(...j), `join(${JSON.stringify(j)})`);
  for (const p of ['C:\\a\\b.vproj', 'c:/A/b/../c.vproj', 'C:\\a\\b\\']) {
    assert.strictEqual(P.resolve(p), W.resolve(p), `resolve(${JSON.stringify(p)})`);
  }
});
