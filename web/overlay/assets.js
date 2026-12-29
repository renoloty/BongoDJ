'use strict';

/**
 * BongoDJ overlay — skin asset manifest (WP12: character skins).
 *
 * Shared by the renderer (preload + fallback lookup), the Setup page
 * (thumbnails) and by _test/asset_check.js so the test verifies exactly the
 * URLs the pages use.  All paths are absolute on purpose: the page is served
 * at /overlay, where relative paths would resolve to /skins/... under the
 * wrong root.
 *
 * Skin inheritance (CONTRACTS.md §5): a child skin may set
 * `"extends": "default"` (one level).  Its `skin.json` is merged shallowly
 * over `skins/default/skin.json`; images listed in `files` are loaded from
 * the child folder and every other image falls back to `/skins/default/`.
 * A skin without `extends` loads every image from its own folder (old API).
 */

(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.BongoAssets = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  // Known character ids, in the exact order the Setup page shows them.
  var CHARACTERS = ['default', 'miku', 'hutao', 'cheems'];

  // Full-canvas 1600x900 layers drawn at (0,0).
  var FULL_CANVAS = [
    'bg_white_card',
    'bg_white_sticker',
    'deck_base',
    'cat_body',
    'desk',
    'face_idle',
    'face_blink',
    'face_vibe',
    'face_hype',
  ];

  // Small sprites whose centre is the pivot.
  var MOVING = ['jog_platter', 'knob_cap', 'fader_cap', 'xfader_cap', 'btn_glow', 'pad_glow'];

  var PAW_SIDES = ['L', 'R'];
  var PAW_POSES = [
    'up',
    'jog',
    'play',
    'cue',
    'scratch_a',
    'scratch_b',
    'knob_a',
    'knob_b',
    // dedicated per-knob poses (arm root fixed at the shoulder); preferred
    // over shifting knob_a/knob_b when present
    'knob_filter',
    'knob_low',
    'knob_mid',
    'knob_hi',
    'fader',
    'xfader',
    // WP14: dedicated pad poses (no fallback; renderer keeps the previous paw
    // when the image is absent)
    'pad_1',
    'pad_2',
    'pad_3',
    'pad_4',
    'pad_5',
    'pad_6',
    'pad_7',
    'pad_8',
  ];

  function names() {
    var out = FULL_CANVAS.concat(MOVING);
    for (var i = 0; i < PAW_SIDES.length; i += 1) {
      for (var j = 0; j < PAW_POSES.length; j += 1) {
        out.push('paw_' + PAW_SIDES[i] + '_' + PAW_POSES[j]);
      }
    }
    return out;
  }

  /** WP14 pad art: a skin still loads when these images are absent. */
  function isOptionalAsset(name) {
    return name === 'pad_glow' || /^paw_[LR]_pad_[1-8]$/.test(name);
  }

  function isValidSkinName(value) {
    return typeof value === 'string' && /^[A-Za-z0-9_-]+$/.test(value);
  }

  /** `?skin=` value -> pinned id or null (absent / unsafe value). */
  function parseSkinPin(value) {
    return isValidSkinName(value) ? value : null;
  }

  /** Helper settings.skin -> id, falling back to `default`. */
  function skinFrom(value) {
    var raw = value && typeof value === 'object' ? value.skin : value;
    return isValidSkinName(raw) ? raw : 'default';
  }

  /** URL pin wins over the helper setting; default when neither is valid. */
  function resolveSkin(pin, helperValue) {
    return parseSkinPin(pin) || skinFrom(helperValue);
  }

  /**
   * Shallow-merge a child skin JSON over the default skin JSON.
   * Top-level keys of the child replace the same key from default entirely
   * (no deep merge, one level of `extends` only).  Non-inheriting JSON is
   * returned as a shallow copy.
   */
  function mergeSkin(child, base) {
    var childObj = child && typeof child === 'object' && !Array.isArray(child) ? child : {};
    var out = {};
    if (childObj.extends === 'default' && base && typeof base === 'object' && !Array.isArray(base)) {
      Object.keys(base).forEach(function (key) {
        out[key] = base[key];
      });
    }
    Object.keys(childObj).forEach(function (key) {
      out[key] = childObj[key];
    });
    return out;
  }

  function skinJsonUrl(skinName) {
    return '/skins/' + skinName + '/skin.json';
  }

  function assetNames(skinJson) {
    var out = names();
    if (skinJson && Array.isArray(skinJson.files)) {
      for (var i = 0; i < skinJson.files.length; i += 1) {
        var extra = skinJson.files[i];
        if (typeof extra === 'string' && extra && out.indexOf(extra) === -1) out.push(extra);
      }
    }
    return out;
  }

  /**
   * [{ name, file, url }] for one skin.
   * With no `skinJson` (legacy call) every image comes from `/skins/<name>/`.
   * With a child `skinJson` (`extends: "default"` + `files`) listed images
   * come from the child folder, all others from `/skins/default/`.
   */
  function list(skinName, skinJson) {
    var name = isValidSkinName(skinName) ? skinName : 'default';
    var json = skinJson && typeof skinJson === 'object' && !Array.isArray(skinJson) ? skinJson : null;
    var inherited = !!(json && json.extends === 'default');
    var childFiles = inherited && Array.isArray(json.files) ? json.files : null;

    return assetNames(json).map(function (assetName) {
      var fromChild = !inherited || !childFiles || childFiles.indexOf(assetName) !== -1;
      var dir = fromChild ? name : 'default';
      return {
        name: assetName,
        file: assetName + '.png',
        url: '/skins/' + dir + '/' + assetName + '.png',
      };
    });
  }

  function urls(skinName, skinJson) {
    return list(skinName, skinJson).map(function (entry) {
      return entry.url;
    });
  }

  return {
    CHARACTERS: CHARACTERS,
    FULL_CANVAS: FULL_CANVAS,
    MOVING: MOVING,
    PAW_SIDES: PAW_SIDES,
    PAW_POSES: PAW_POSES,
    isOptionalAsset: isOptionalAsset,
    isValidSkinName: isValidSkinName,
    parseSkinPin: parseSkinPin,
    skinFrom: skinFrom,
    resolveSkin: resolveSkin,
    mergeSkin: mergeSkin,
    skinJsonUrl: skinJsonUrl,
    names: names,
    list: list,
    urls: urls,
  };
});
