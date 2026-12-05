// Inline Phosphor (regular) SVGs for <i data-icon="name">.
// build/icons.json: the icons the screen names (data-icon="…" and icon: '…'), collected by bundle.js
const ICONS = require('../../build/icons.json');

function svg(name) {
  if (!ICONS[name]) throw new Error('icon not bundled: ' + name);
  return ICONS[name];
}

function hydrate(root = document) {
  for (const el of root.querySelectorAll('i[data-icon]:not([data-done])')) {
    el.innerHTML = svg(el.dataset.icon);
    el.setAttribute('aria-hidden', 'true');
    el.dataset.done = '1';
  }
}

module.exports = { hydrate, svg };
