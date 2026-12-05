'use strict';
// Node's path.win32, the part the screen uses, in plain JS: a page without Node (Tauri's WebView2) has no 'path'.
// bundle.js swaps it in for require('path') in the screen's bundle; tests and the CLI keep Node's own. Paths are
// Windows paths ('/' read as '\'). shortcut: drive-relative paths ('C:a') are treated as 'C:\a'; Sori only ever gets
// absolute paths from dialogs and drops, revisit if a relative one ever reaches here.
const SEP = '\\';
const isSep = (c) => c === '\\' || c === '/';

// [root, rest]: 'C:\' / '\\server\share\' / '\' / '' (relative)
function split(p) {
  const s = String(p).replace(/\//g, SEP);
  const unc = /^\\\\[^\\]+\\[^\\]+/.exec(s);
  const tail = (at) => s.slice(at).replace(/^\\+/, '');
  if (unc) return [unc[0] + SEP, tail(unc[0].length)];
  const drive = /^[a-zA-Z]:/.exec(s);
  if (drive) return [drive[0] + SEP, tail(2)];
  if (s.startsWith(SEP)) return [SEP, tail(1)];
  return ['', s];
}

function normalize(p) {
  const [root, rest] = split(p), out = [];
  for (const part of rest.split(SEP)) {
    if (!part || part === '.') continue;
    if (part === '..') {
      if (out.length && out[out.length - 1] !== '..') out.pop();
      else if (!root) out.push('..');
    } else out.push(part);
  }
  const body = out.join(SEP), trail = isSep(String(p).slice(-1)) && body ? SEP : '';
  return (root + body + trail) || '.';
}

const join = (...parts) => normalize(parts.filter((x) => x !== '').join(SEP) || '.');
const isAbsolute = (p) => /^[\\/]/.test(p) || /^[a-zA-Z]:[\\/]/.test(p);
const resolve = (...parts) => {
  let at = parts.length - 1;
  while (at > 0 && !isAbsolute(parts[at])) at--;
  return normalize(join(...parts.slice(at))).replace(/(.)\\$/, (m, c) => (c === ':' ? m : c));
};

// cut from the string as given (Node keeps its separators): root, the folder part, the last name. As Node, a UNC
// share is a root for dirname only (basename('\\server\share') is 'share')
const ROOT = /^[\\/]{2}[^\\/]+[\\/]+[^\\/]+[\\/]?|^[a-zA-Z]:[\\/]?|^[\\/]/, DRIVE = /^[a-zA-Z]:/;
function last(p, rootRe = ROOT) {
  const s = String(p), m = rootRe.exec(s);
  const rootLen = m ? m[0].length : 0;
  let end = s.length;
  while (end > rootLen && isSep(s[end - 1])) end--;
  let at = end;
  while (at > rootLen && !isSep(s[at - 1])) at--;
  const dirEnd = at > rootLen ? at - 1 : rootLen; // one separator off, as Node ('C:\a\\b' -> 'C:\a\')
  return { root: s.slice(0, rootLen), dir: s.slice(0, dirEnd), name: s.slice(at, end) };
}
function dirname(p) {
  const { root, dir } = last(p);
  return dir || root || '.';
}
function basename(p, ext) {
  const { name } = last(p, DRIVE);
  return ext && name.endsWith(ext) && name !== ext ? name.slice(0, -ext.length) : name;
}
function extname(p) {
  const { name } = last(p, DRIVE), at = name.lastIndexOf('.');
  return at <= 0 ? '' : name.slice(at);
}

module.exports = { sep: SEP, join, normalize, resolve, isAbsolute, dirname, basename, extname };
