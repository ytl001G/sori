'use strict';
// require('fs') in the screen's bundle (bundle.js): modules shared with the CLI load it at the top but the page never
// reaches those paths (files go through core/disk.js). A call that does get here fails loudly.
module.exports = new Proxy({}, {
  get: (_t, k) => () => { throw new Error(`no fs in the page (fs.${String(k)}): use core/disk.js`); },
});
