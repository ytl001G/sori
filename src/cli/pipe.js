// Local channel for `sori live`: one JSON request line per connection, one JSON reply line. A Windows named
// pipe (a unix socket elsewhere), never a network port. SORI_PIPE overrides the name (smoke runs use their own).
// The app's pipe has a random name, written to `nameFile()` in the user's own app data folder: another account on
// the computer can neither read it nor take the name first (a name made from the user name could be taken first,
// and the CLI would then talk to that account's program). Pipe names are listed to every account, though, and a name
// a crashed run left could be served by another account's program: the file also holds a secret, each reply carries
// proof(secret, the request's nonce), and a reply without it counts as no app (the Rust client: sori_core::live).
const crypto = require('crypto');
const fs = require('fs');
const net = require('net');
const os = require('os');
const path = require('path');

const OPS = ['state', 'commands', 'run', 'select', 'script', 'verb', 'settings', 'find', 'history'];
const MAX = 1 << 16; // request bytes

// <app data>/Sori/live-pipe (Electron's userData folder of Sori, other accounts cannot read it)
function nameFile() {
  const home = os.homedir();
  const base = process.platform === 'win32' ? process.env.APPDATA || path.join(home, 'AppData', 'Roaming')
    : process.platform === 'darwin' ? path.join(home, 'Library', 'Application Support')
      : process.env.XDG_CONFIG_HOME || path.join(home, '.config');
  return path.join(base, 'Sori', 'live-pipe');
}
const full = (id) => (process.platform === 'win32' ? '\\\\.\\pipe\\' + id : path.join(os.tmpdir(), id + '.sock'));
const proof = (secret, nonce) => crypto.createHash('sha1').update(secret + nonce).digest('hex');
// the CLI's pipe { where, secret }: SORI_PIPE (smoke runs: no secret), else the one the running app wrote down;
// null: no app has served one
function name(file = nameFile()) {
  if (process.env.SORI_PIPE) return { where: full(process.env.SORI_PIPE), secret: null };
  try {
    const [id, secret = null] = fs.readFileSync(file, 'utf8').trim().split(/\s+/);
    return { where: full(id), secret };
  } catch { return null; }
}

// main.js: handle(req) -> Promise<reply>; only known ops get through. A new random name each run, written down once
// it listens (SORI_PIPE: that name, nothing written)
function serve(handle, file = nameFile()) {
  const id = process.env.SORI_PIPE || 'sori-live-' + crypto.randomBytes(16).toString('hex');
  const secret = crypto.randomBytes(16).toString('hex'); // stays in this process and the user's own name file
  const srv = net.createServer((sock) => {
    let buf = '';
    sock.setEncoding('utf8');
    sock.on('error', () => {});
    sock.on('data', async (d) => {
      buf += d;
      if (buf.length > MAX) return sock.destroy();
      const nl = buf.indexOf('\n');
      if (nl < 0) return;
      sock.removeAllListeners('data');
      let req = null, res;
      try { req = JSON.parse(buf.slice(0, nl)); } catch { /* reported below */ }
      const nonce = typeof req?.nonce === 'string' ? req.nonce : null; // for the proof, not for the app
      if (req && typeof req === 'object') delete req.nonce;
      const known = req && typeof req === 'object' && OPS.includes(req.op);
      // ping: answered here, never queued behind the page (the other shell's "is a Sori running" check)
      if (req?.op === 'ping') res = { ok: true };
      else if (!known) res = { ok: false, error: 'BAD_REQUEST', message: 'ops: ' + OPS.join(', ') };
      else {
        try { res = await handle(req); } catch (e) { res = { ok: false, error: 'FAILED', message: e.message }; }
      }
      if (nonce !== null) res = { ...res, proof: proof(secret, nonce) };
      if (!sock.destroyed) sock.end(JSON.stringify(res) + '\n');
    });
  });
  srv.on('error', () => {}); // could not listen: no live mode in this run
  srv.listen(full(id), () => {
    if (process.env.SORI_PIPE) return;
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, id + ' ' + secret);
    } catch { /* not written: sori live answers NO_APP */ }
  });
  return srv;
}

// CLI: send one request; rejects with code NO_APP (nothing listening), TIMEOUT or PIPE_ERROR
function request(req, ms, pipe = name()) {
  if (!pipe) return Promise.reject(Object.assign(new Error('Sori is not running'), { code: 'NO_APP' }));
  return new Promise((resolve, reject) => {
    const sock = net.connect(pipe.where), nonce = crypto.randomBytes(16).toString('hex');
    let buf = '';
    const fail = (code, message) => {
      clearTimeout(timer);
      sock.destroy();
      reject(Object.assign(new Error(message), { code }));
    };
    const timer = setTimeout(() => fail('TIMEOUT', `Sori did not answer within ${ms / 1000} s`), ms);
    sock.setEncoding('utf8');
    // the app drops a request still queued past this (live.js answers TIMEOUT): it never acts after we gave up
    sock.on('connect', () => sock.write(JSON.stringify({ ...req, nonce, deadline: Date.now() + ms }) + '\n'));
    sock.on('data', (d) => { buf += d; });
    sock.on('end', () => {
      clearTimeout(timer);
      let res;
      try { res = JSON.parse(buf); } catch { return fail('PIPE_ERROR', 'Sori sent an unreadable reply'); }
      // not the app (another account's program on a name a crashed run left): as no app at all
      if (pipe.secret && res?.proof !== proof(pipe.secret, nonce)) return fail('NO_APP', 'Sori is not running');
      resolve(res);
    });
    sock.on('error', (e) => {
      const away = ['ENOENT', 'ECONNREFUSED'].includes(e.code);
      fail(away ? 'NO_APP' : 'PIPE_ERROR', e.code === 'ENOENT' ? 'Sori is not running' : e.message);
    });
  });
}

module.exports = { name, serve, request, proof };
