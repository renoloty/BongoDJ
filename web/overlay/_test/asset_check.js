#!/usr/bin/env node
'use strict';

/**
 * Acceptance check for the overlay page.
 *
 *   node web/overlay/_test/asset_check.js --base http://127.0.0.1:7788
 *
 * It fetches /overlay, extracts every src/href (and CSS url()) the page
 * references, then fetches every skin asset from the shared manifest used by
 * the renderer.  Every URL must be absolute and answer 200 with the expected
 * content type.  No browser or npm dependency needed.
 */

const path = require('path');
const BongoAssets = require('../assets.js');

function arg(name, fallback) {
  const i = process.argv.indexOf(name);
  if (i !== -1 && i + 1 < process.argv.length) return process.argv[i + 1];
  const pref = name + '=';
  const hit = process.argv.find((a) => a.startsWith(pref));
  return hit ? hit.slice(pref.length) : fallback;
}

const BASE = arg('--base', 'http://127.0.0.1:7777');
const SKIN = arg('--skin', 'default');
const REQUIRE_WP9 = arg('--require-wp9', '0') === '1';
const REQUIRE_WP14 = arg('--require-wp14', '0') === '1';

const failures = [];
const checked = new Set();
let passCount = 0;

function fail(message) {
  failures.push(message);
  console.log('FAIL  ' + message);
}

function ok(message) {
  passCount += 1;
  console.log('  ok  ' + message);
}

function resolveUrl(ref) {
  return new URL(ref, BASE).href;
}

function isLocalRef(ref) {
  if (!ref) return false;
  if (ref.startsWith('#')) return false;
  if (ref.startsWith('data:') || ref.startsWith('mailto:') || ref.startsWith('javascript:')) return false;
  if (ref.startsWith('//')) return false;
  if (/^https?:\/\//i.test(ref)) return false;
  return true;
}

async function fetchUrl(url, label) {
  let res;
  try {
    res = await fetch(url, { redirect: 'follow' });
  } catch (err) {
    fail(`${label} fetch error: ${err.message} (${url})`);
    return null;
  }
  let buf;
  try {
    buf = Buffer.from(await res.arrayBuffer());
  } catch (err) {
    fail(`${label} body read error: ${err.message} (${url})`);
    return null;
  }
  return { res, buf };
}

async function checkUrl(url, label, expectType, allowMissing) {
  const key = url + '|' + label;
  if (checked.has(key)) return null;
  checked.add(key);

  const got = await fetchUrl(url, label);
  if (!got) return null;
  const { res, buf } = got;
  const type = res.headers.get('content-type') || '';

  if (res.status !== 200) {
    if (allowMissing && res.status === 404) {
      ok(`${label} optional missing (renderer fallback)`);
      return null;
    }
    fail(`${label} -> HTTP ${res.status} (${url})`);
    return null;
  }
  if (buf.length === 0) {
    fail(`${label} -> empty body (${url})`);
    return null;
  }
  if (expectType && !type.toLowerCase().includes(expectType)) {
    fail(`${label} -> content-type "${type}", expected ${expectType} (${url})`);
    return null;
  }
  ok(`${label} ${res.status} ${type.split(';')[0]} ${buf.length} B`);
  return { res, buf, type };
}

function extractRefs(html) {
  const refs = [];
  const re = /\b(?:src|href)\s*=\s*["']([^"']+)["']/gi;
  let m;
  while ((m = re.exec(html)) !== null) refs.push(m[1]);
  return refs;
}

function extractCssUrls(css) {
  const refs = [];
  const re = /url\(\s*["']?([^"')]+)["']?\s*\)/gi;
  let m;
  while ((m = re.exec(css)) !== null) refs.push(m[1]);
  return refs;
}

async function main() {
  console.log(`base: ${BASE}`);
  console.log(`skin: ${SKIN}`);
  console.log('');

  /* 1. the page itself ------------------------------------------------ */
  const pageUrl = resolveUrl('/overlay');
  const page = await checkUrl(pageUrl, '/overlay', 'text/html');
  if (!page) {
    finish();
    return;
  }
  const html = page.buf.toString('utf8');

  if (!/id=["']stage["']/.test(html)) fail('/overlay has no <canvas id="stage">');
  else ok('page has <canvas id="stage">');

  if (!html.includes('/web/overlay/overlay.js')) fail('page does not load /web/overlay/overlay.js (absolute)');
  else ok('page loads overlay.js from an absolute path');

  /* 2. every src/href the page uses ---------------------------------- */
  const refs = extractRefs(html);
  const localRefs = [];
  for (const ref of refs) {
    if (!isLocalRef(ref)) continue;
    if (!ref.startsWith('/')) {
      fail(`page reference is relative, must be absolute: ${ref}`);
      continue;
    }
    localRefs.push(ref);
  }
  if (!localRefs.length) fail('page has no local asset references');
  else ok(`page exposes ${localRefs.length} local asset reference(s)`);

  const seen = new Set();
  for (const ref of localRefs) {
    if (seen.has(ref)) continue;
    seen.add(ref);
    const typeHint = ref.endsWith('.css') ? 'text/css'
      : ref.endsWith('.js') ? 'javascript'
      : ref.endsWith('.html') ? 'text/html'
      : undefined;
    const got = await checkUrl(resolveUrl(ref), ref, typeHint);
    if (got && ref.endsWith('.css')) {
      // CSS must not pull in relative files either.
      const css = got.buf.toString('utf8');
      for (const cssRef of extractCssUrls(css)) {
        if (!isLocalRef(cssRef)) continue;
        if (!cssRef.startsWith('/')) fail(`CSS reference is relative: ${cssRef} (${ref})`);
        else {
          const cssType = cssRef.endsWith('.png') ? 'image/png' : undefined;
          await checkUrl(resolveUrl(cssRef), cssRef, cssType);
        }
      }
    }
  }

  /* 3. skin.json (WP12: child skin may extend default) ---------------- */
  const skinUrl = resolveUrl(BongoAssets.skinJsonUrl(SKIN));
  const skinFile = await checkUrl(skinUrl, 'skin.json', 'application/json');
  let skinJson = null;
  if (skinFile) {
    try {
      skinJson = JSON.parse(skinFile.buf.toString('utf8'));
      ok('skin.json parses as JSON');
    } catch (err) {
      fail('skin.json is not valid JSON: ' + err.message);
    }
  }
  let mergedSkinJson = skinJson;
  if (skinJson && skinJson.extends !== undefined) {
    if (skinJson.extends !== 'default') {
      fail(`skin.json extends "${skinJson.extends}" (only "default" is supported)`);
    } else if (SKIN !== 'default') {
      const baseUrl = resolveUrl(BongoAssets.skinJsonUrl('default'));
      const baseFile = await checkUrl(baseUrl, 'default/skin.json', 'application/json');
      let baseJson = null;
      if (baseFile) {
        try {
          baseJson = JSON.parse(baseFile.buf.toString('utf8'));
        } catch (err) {
          fail('default/skin.json is not valid JSON: ' + err.message);
        }
      }
      if (baseJson) {
        mergedSkinJson = BongoAssets.mergeSkin(skinJson, baseJson);
        ok(`${SKIN} extends default (shallow merge)`);
      }
    }
  }
  if (mergedSkinJson) {
    if (!Array.isArray(mergedSkinJson.canvas) || mergedSkinJson.canvas.length !== 2) fail('skin.json canvas must be [w,h]');
    else ok(`skin canvas ${mergedSkinJson.canvas[0]}x${mergedSkinJson.canvas[1]}`);
    for (const key of ['jogs', 'knobs', 'faders']) {
      if (!mergedSkinJson[key] || typeof mergedSkinJson[key] !== 'object') fail(`skin.json missing "${key}"`);
    }
  }

  /* WP14 package: all pad positions, and own pad art with own paws ---- */
  if (REQUIRE_WP14) {
    const pads = (mergedSkinJson && mergedSkinJson.pads) || {};
    for (const side of ['L', 'R']) {
      const bad = [];
      for (let n = 1; n <= 8; n += 1) {
        const pos = pads[side] && pads[side][String(n)];
        if (!Array.isArray(pos) || pos.length !== 2 || !pos.every(Number.isFinite)) bad.push(n);
      }
      if (bad.length) fail(`skin.json pads.${side} missing/invalid key(s): ${bad.join(', ')}`);
      else ok(`skin.json pads.${side} has keys 1..8`);
    }
    const files = skinJson && Array.isArray(skinJson.files) ? skinJson.files : [];
    if (skinJson && skinJson.extends === 'default' && files.some((n) => String(n).startsWith('paw_'))) {
      const lacking = [];
      for (const side of ['L', 'R']) {
        for (let n = 1; n <= 8; n += 1) {
          if (!files.includes(`paw_${side}_pad_${n}`)) lacking.push(`paw_${side}_pad_${n}`);
        }
      }
      if (lacking.length) fail(`${SKIN} has its own paws but "files" lacks: ${lacking.join(', ')}`);
      else ok(`${SKIN} "files" lists all 16 pad paws`);
    }
  }

  /* 4. every asset from the renderer manifest ------------------------- */
  const assets = BongoAssets.list(SKIN, skinJson);
  ok(`asset manifest lists ${assets.length} skin images`);

  const wp9Assets = new Set(['cat_body', 'desk', 'btn_glow', 'paw_L_play', 'paw_L_cue', 'paw_R_play', 'paw_R_cue']);
  // WP9/WP14 images are optional by contract (old skins must keep working).
  // Pass --require-wp9 1 / --require-wp14 1 when validating the complete art
  // package. A file explicitly declared in a child skin's `files` is never optional.
  const declaredFiles = new Set(
    skinJson && Array.isArray(skinJson.files) ? skinJson.files.filter((n) => typeof n === 'string') : []
  );

  for (const entry of assets) {
    if (!entry.url.startsWith('/')) {
      fail(`manifest asset is not absolute: ${entry.url}`);
      continue;
    }
    const optional =
      (wp9Assets.has(entry.name) && !REQUIRE_WP9) ||
      (BongoAssets.isOptionalAsset(entry.name) && !REQUIRE_WP14);
    const allowMissing = optional && !declaredFiles.has(entry.name);
    const got = await checkUrl(resolveUrl(entry.url), entry.file, 'image/png', allowMissing);
    if (!got) continue;
    const sig = got.buf.subarray(0, 8);
    const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    if (!sig.equals(png)) fail(`${entry.file} is not a PNG (bad signature)`);
  }

  /* 5. skin layer names used by the renderer ------------------------- */
  if (mergedSkinJson && Array.isArray(mergedSkinJson.layers)) {
    for (const layer of mergedSkinJson.layers) {
      if (layer.startsWith('@')) {
        if (!['@moving', '@face', '@paws', '@head', '@buttons'].includes(layer)) fail(`unknown special layer ${layer}`);
      } else if (!mergedSkinJson[layer] && !assets.some((a) => a.name === layer)) {
        fail(`skin.layers entry "${layer}" has no asset in the manifest`);
      }
    }
    ok('skin.layers references known assets/specials');
  }

  finish();
}

function finish() {
  console.log('');
  if (failures.length) {
    console.log(`RESULT: FAIL — ${failures.length} problem(s), ${passCount} checks passed`);
    for (const f of failures) console.log('  - ' + f);
    process.exit(1);
  }
  console.log(`RESULT: PASS — ${passCount} checks, ${checked.size} URLs fetched`);
}

main().catch((err) => {
  console.error(err && err.stack ? err.stack : err);
  process.exit(1);
});
