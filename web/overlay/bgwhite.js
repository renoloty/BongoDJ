'use strict';

/**
 * BongoDJ overlay — pure helpers for the white-background toggle.
 *
 * Shared by overlay.js (browser) and _test/logic_test.js (node) so the
 * precedence rule is tested exactly as the page uses it:
 *   ?white=0|1|card|sticker pinned for this source  >  helper settings  >  off/sticker
 */

(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.BongoBgWhite = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  /**
   * `?white=` query value -> pin object or null:
   *   '0'              -> { on: false, style: null }
   *   '1'              -> { on: true, style: null }  (style follows helper)
   *   'card'/'sticker' -> { on: true, style: 'card' | 'sticker' }
   *   absent/invalid   -> null
   */
  function parseWhitePin(value) {
    if (value === '0') return { on: false, style: null };
    if (value === '1') return { on: true, style: null };
    if (value === 'card' || value === 'sticker') return { on: true, style: value };
    return null;
  }

  /** Legacy boolean view of `?white=`: 0 -> false, 1/card/sticker -> true, else null. */
  function parseWhite(value) {
    var pin = parseWhitePin(value);
    return pin ? pin.on : null;
  }

  /** Helper value from snapshot/event -> boolean. */
  function fromBool(value) {
    return value === true;
  }

  /** Helper style from snapshot/event -> 'card' | 'sticker' (default sticker). */
  function styleFrom(value) {
    return value === 'card' ? 'card' : 'sticker';
  }

  /** Legacy helper: URL boolean pin wins, then helper setting, otherwise false. */
  function resolveBgWhite(pinned, helperValue) {
    if (pinned === true || pinned === false) return pinned;
    return helperValue === true;
  }

  /**
   * Resolve the background for this source.
   * pin = parseWhitePin(...), helper = { bgWhite, bgStyle }.
   * Returns { on: boolean, style: 'card' | 'sticker' }.
   */
  function resolveWhite(pin, helper) {
    var settings = helper && typeof helper === 'object' ? helper : {};
    var helperOn = fromBool(settings.bgWhite);
    var helperStyle = styleFrom(settings.bgStyle);
    if (!pin) return { on: helperOn, style: helperStyle };
    if (!pin.on) return { on: false, style: helperStyle };
    return { on: true, style: pin.style || helperStyle };
  }

  return {
    parseWhitePin: parseWhitePin,
    parseWhite: parseWhite,
    fromBool: fromBool,
    styleFrom: styleFrom,
    resolveBgWhite: resolveBgWhite,
    resolveWhite: resolveWhite,
  };
});
