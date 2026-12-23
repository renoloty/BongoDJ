'use strict';
/* node web/monitor/_test/i18n_test.js — the /setup dictionary is complete and reversible. */
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const { PAIRS } = require('../i18n.js');

const dir = path.join(__dirname, '..');
const html = fs.readFileSync(path.join(dir, 'index.html'), 'utf8');
const js = fs.readFileSync(path.join(dir, 'monitor.js'), 'utf8');
const english = new Set(PAIRS.map(([en]) => en));
const vietnamese = new Set(PAIRS.map(([, vi]) => vi));

assert.strictEqual(english.size, PAIRS.length, 'duplicate English text');
assert.strictEqual(vietnamese.size, PAIRS.length, 'duplicate Vietnamese text');
for (const [en, vi] of PAIRS) {
  const vars = (text) => (text.match(/\{\w+\}/g) || []).sort().join();
  assert.strictEqual(vars(en), vars(vi), `placeholders differ: ${en}`);
}
for (const [, key] of js.matchAll(/\bt\('([^']+)'/g)) assert(english.has(key), `not in the dictionary: ${key}`);
const accents = /[àáảãạăằắẳẵặâầấẩẫậđèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵ]/i;
for (const [name, source] of [['index.html', html.replace('Tiếng Việt', '')], ['monitor.js', js]]) {
  source.split('\n').forEach((line, i) => assert(!accents.test(line), `${name}:${i + 1} is not English: ${line.trim()}`));
}
console.log(`i18n: ${PAIRS.length} texts OK`);
