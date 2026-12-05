// Reading a script file for 대본 넣기 and `sori script import` (spec §5-5): bytes through core/disk.js (the app's
// host, or Node), parsed here. .xlsx = the first sheet (read-excel-file's universal build, which takes the bytes);
// .txt / .csv / .tsv are decoded as UTF-8, else CP949 (core/script.js).
const { disk } = require('./disk');
const SC = require('./script');

async function readScript(file) {
  const bytes = await disk().readFile(file);
  if (/\.xlsx$/i.test(file)) {
    const ab = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    return SC.fromTable(await require('read-excel-file/universal').readSheet(ab));
  }
  const s = SC.decodeText(bytes);
  return /\.txt$/i.test(file) ? SC.fromTxt(s) : SC.fromTable(SC.parseCsv(s));
}

module.exports = { readScript };
