// npm test's last part: the Rust ports' own tests. sori-cli's parity.rs runs the Node CLI and the Rust one on the same
// files and compares their answers and saved bytes, so a rule changed on one side only fails here; sori-core's check
// its .vproj, sound packing and WAV bytes against the JS modules' fixtures.
const fs = require('fs'), path = require('path');
const cargo = path.join(process.env.USERPROFILE || '', '.cargo', 'bin', 'cargo');
const r = require('child_process').spawnSync(fs.existsSync(cargo + '.exe') ? cargo : 'cargo',
  ['test', '-q', '-p', 'sori-core', '-p', 'sori-cli', '-p', 'sori-app'],
  { cwd: path.join(__dirname, '..', 'src-tauri'), stdio: 'inherit', windowsHide: true });
process.exit(r.status === 0 ? 0 : 1);
