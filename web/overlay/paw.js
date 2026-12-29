'use strict';

/**
 * BongoDJ overlay — paw state machine (pure, no DOM).
 *
 * Loaded by the page as window.BongoPaw and by the Node tests through
 * require().  The rules come from PLAN.md §5 and tasks/WP2_overlay.md:
 *
 *   - deck / channel 1 -> screen R, deck / channel 2 -> screen L
 *   - xfader + hp_mix go to the free paw; if both are busy, the paw that
 *     acted most recently gets them
 *   - fx_*, browse* and load_* always use the screen-right paw
 *   - jog touch > held button > recently moved abs/rel > up
 *   - buttons/touch hold until release (80 ms minimum); abs/rel hold for
 *     250 ms after their last event
 *   - Play/Cue and the 8 pads use dedicated poses with no asset fallback;
 *     while their art is missing the renderer keeps the last visible paw
 *
 * CONTROL_TABLE below is deliberately the single place where a control is
 * mapped to a pose.  Pads use the dynamic pose pad_<1..8>.
 */

(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.BongoPaw = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  /* ------------------------------------------------------------------ */
  /* tuning                                                              */
  /* ------------------------------------------------------------------ */

  var MIN_BTN_HOLD_MS = 80; // a tap must be visible for at least this long
  var AXIS_HOLD_MS = 250; // CC / rel paw stays this long after last event
  var KNOB_TOGGLE_DELTA = 0.02; // EQ value change that flips knob_a <-> knob_b
  var MAX_PRESS_MS = 60000; // safety net for a lost button-up event
  var SCRATCH_MEMORY_MS = 300; // "is scratching" window for the face

  /* ------------------------------------------------------------------ */
  /* control -> pose mapping                                             */
  /* ------------------------------------------------------------------ */
  /* owner: 'deck'    -> deckOnScreen[deck]
   *        'channel' -> channelOnScreen[deck]
   *        'R'       -> screen right paw, always
   *        'mixer'   -> free paw (xfader / hp_mix)
   * offset: knob pose is drawn at MID; 'hi'/'low' shift the whole paw by
   *         skin.paws[side].knobOffset.hi|low
   */
  // Simplified per user (2026-12-09; pads added in WP14): the cat only
  // reacts to jog (touch / rotate, both decks), Play, Cue, the 8 pads,
  // EQ Hi/Mid/Low and Filter. Every other control ID is ignored on purpose.
  var CONTROL_TABLE = {
    // deck controls
    play: { owner: 'deck', pose: 'play' },
    cue: { owner: 'deck', pose: 'cue' },
    // dynamic pose: pad_<M> derived from the parsed pad number
    pad: { owner: 'deck', pose: 'pad' },
    jog_touch: { owner: 'deck', pose: 'jog' },
    jog: { owner: 'deck', pose: 'jog' },
    jog_edge: { owner: 'deck', pose: 'jog' },

    // channel strip
    eq_hi: { owner: 'channel', pose: 'knob', offset: 'hi' },
    eq_mid: { owner: 'channel', pose: 'knob', offset: null },
    eq_low: { owner: 'channel', pose: 'knob', offset: 'low' },
    filter: { owner: 'channel', pose: 'knob', offset: 'filter' },
  };

  /* ------------------------------------------------------------------ */
  /* control id parsing                                                  */
  /* ------------------------------------------------------------------ */

  /**
   * "eq_hi_2"       -> { base: "eq_hi", deck: "2" }
   * "pad_2_5"       -> { base: "pad",   deck: "2", pad: 5 }
   * "xfader"        -> { base: "xfader", deck: null }
   * "jog_touch_1"   -> { base: "jog_touch", deck: "1" }
   */
  function parseControl(id) {
    if (typeof id !== 'string' || !id) return null;

    var pad = /^pad_([12])_([1-8])$/.exec(id);
    if (pad) return { id: id, base: 'pad', deck: pad[1], pad: Number(pad[2]) };

    var suffixed = /^(.+)_([12])$/.exec(id);
    if (suffixed && CONTROL_TABLE[suffixed[1]]) {
      return { id: id, base: suffixed[1], deck: suffixed[2] };
    }
    if (CONTROL_TABLE[id]) return { id: id, base: id, deck: null };
    return null;
  }

  /* ------------------------------------------------------------------ */
  /* state                                                               */
  /* ------------------------------------------------------------------ */

  function newPaw(side) {
    return {
      side: side,
      records: new Map(),
      lastActivity: -Infinity,
    };
  }

  function createState(options) {
    var opts = options || {};
    var deckMap = opts.deckOnScreen || { 1: 'R', 2: 'L' };
    return {
      opts: {
        deckOnScreen: deckMap,
        channelOnScreen: opts.channelOnScreen || deckMap,
        maxPressMs: Number.isFinite(opts.maxPressMs) ? opts.maxPressMs : MAX_PRESS_MS,
      },
      paws: { L: newPaw('L'), R: newPaw('R') },
      mixerOwner: { xfader: null, hp_mix: null },
      seq: 0,
      lastActivity: -Infinity,
      lastEvent: null,
    };
  }

  function poseForParsed(parsed, info) {
    if (parsed && parsed.base === 'pad' && parsed.pad) return 'pad_' + parsed.pad;
    return info.pose;
  }

  function newRecord(parsed, info, kind, now, seq) {
    return {
      id: parsed.id,
      base: parsed.base,
      deck: parsed.deck,
      kind: kind,
      pose: poseForParsed(parsed, info),
      offset: info.offset || null,
      down: false,
      pressAt: now,
      expiry: now,
      lastAt: now,
      lastDeltaAt: -Infinity,
      seq: seq,
      value: 0,
      alt: 0, // knob_a (0) / knob_b (1)
      scratch: null, // 'a' | 'b'
    };
  }

  function deckSide(state, kind, deck) {
    var map = kind === 'channel' ? state.opts.channelOnScreen : state.opts.deckOnScreen;
    var side = map ? map[deck] : null;
    if (side === 'L' || side === 'R') return side;
    return deck === '2' ? 'L' : 'R';
  }

  function fixedSide(state, info, deck) {
    if (!info) return null;
    if (info.owner === 'R') return 'R';
    if (info.owner === 'mixer') return null;
    return deckSide(state, info.owner, deck);
  }

  /* ------------------------------------------------------------------ */
  /* lifecycle helpers                                                   */
  /* ------------------------------------------------------------------ */

  function isLive(rec, now) {
    if (rec.kind === 'btn' || rec.kind === 'touch') {
      return rec.down || now < rec.expiry;
    }
    return now < rec.expiry;
  }

  function prune(state, side, now) {
    var paw = state.paws[side];
    paw.records.forEach(function (rec, id) {
      if (rec.down && now - rec.pressAt > state.opts.maxPressMs) {
        // Release event was lost (device unplugged, helper restarted): drop it.
        rec.down = false;
        rec.expiry = now;
      }
      if (!rec.down && now >= rec.expiry) {
        paw.records.delete(id);
        if (state.mixerOwner[id] === side) state.mixerOwner[id] = null;
      }
    });
  }

  function chooseRecord(state, side, now) {
    var bestTouch = null;
    var bestBtn = null;
    var bestAxis = null;

    state.paws[side].records.forEach(function (rec) {
      if (!isLive(rec, now)) return;
      if (rec.kind === 'touch') {
        if (!bestTouch || rec.seq > bestTouch.seq) bestTouch = rec;
      } else if (rec.kind === 'btn') {
        if (!bestBtn || rec.seq > bestBtn.seq) bestBtn = rec;
      } else if (!bestAxis || rec.seq > bestAxis.seq) {
        bestAxis = rec;
      }
    });

    return bestTouch || bestBtn || bestAxis;
  }

  function poseFor(state, side, now) {
    var t = Number.isFinite(now) ? now : 0;
    prune(state, side, t);
    var rec = chooseRecord(state, side, t);
    if (!rec) {
      return {
        side: side,
        pose: 'up',
        control: null,
        kind: null,
        offset: null,
        value: null,
        scratch: null,
      };
    }

    var pose = rec.pose;
    if (rec.pose === 'knob') pose = rec.alt ? 'knob_b' : 'knob_a';
    if (rec.kind === 'touch') {
      if (rec.scratch === 'a') pose = 'scratch_a';
      else if (rec.scratch === 'b') pose = 'scratch_b';
      else pose = 'jog';
    }

    return {
      side: side,
      pose: pose,
      control: rec.id,
      kind: rec.kind,
      offset: rec.offset,
      value: rec.value,
      scratch: rec.scratch,
    };
  }

  function isBusy(state, side, now) {
    return poseFor(state, side, now).pose !== 'up';
  }

  function mixerSide(state, id, now) {
    var owner = state.mixerOwner[id];
    if (owner) {
      if (state.paws[owner].records.has(id)) return owner;
      state.mixerOwner[id] = null;
    }

    var busyL = isBusy(state, 'L', now);
    var busyR = isBusy(state, 'R', now);
    var side;
    if (busyL !== busyR) {
      side = busyL ? 'R' : 'L';
    } else {
      // both free or both busy -> most recently active paw (documented tie:
      // R when neither paw has ever acted)
      side = state.paws.R.lastActivity >= state.paws.L.lastActivity ? 'R' : 'L';
    }
    state.mixerOwner[id] = side;
    return side;
  }

  /* ------------------------------------------------------------------ */
  /* event application                                                   */
  /* ------------------------------------------------------------------ */

  function apply(state, ev, now) {
    if (!state || !ev || typeof ev.id !== 'string') return null;
    var parsed = parseControl(ev.id);
    if (!parsed) return null;
    var info = CONTROL_TABLE[parsed.base];
    if (!info) return null;

    var kind = ev.kind;
    if (kind !== 'btn' && kind !== 'touch' && kind !== 'abs' && kind !== 'rel') return null;

    var value = Number(ev.v);
    if (!Number.isFinite(value)) return null;

    var t = Number.isFinite(now) ? now : 0;
    var side = fixedSide(state, info, parsed.deck);
    if (!side) side = mixerSide(state, ev.id, t);
    if (!side) return null;

    var paw = state.paws[side];
    prune(state, side, t);

    var rec = paw.records.get(ev.id) || null;
    state.seq += 1;
    var seq = state.seq;

    paw.lastActivity = t;
    state.lastActivity = t;
    state.lastEvent = { id: ev.id, kind: kind, v: value, at: t, side: side };

    if (kind === 'btn' || kind === 'touch') {
      var down = value >= 0.5;
      if (down) {
        if (!rec || rec.kind !== kind) {
          rec = newRecord(parsed, info, kind, t, seq);
        }
        rec.down = true;
        rec.pressAt = t;
        rec.expiry = t + state.opts.maxPressMs;
        rec.lastAt = t;
        rec.seq = seq;
        rec.value = value;
        rec.pose = poseForParsed(parsed, info);
        rec.offset = info.offset || null;
        rec.alt = 0;
        rec.scratch = null;
        paw.records.set(ev.id, rec);
      } else if (rec && rec.kind === kind) {
        // A release keeps the record's press `seq`: letting go of an older
        // button must not pull the paw back from a newer one still held.
        rec.down = false;
        rec.value = value;
        rec.lastAt = t;
        rec.scratch = null;
        rec.expiry = Math.max(t, rec.pressAt + MIN_BTN_HOLD_MS);
      }
      return side;
    }

    if (kind === 'abs') {
      var isNew = !rec || rec.kind !== 'abs';
      if (isNew) rec = newRecord(parsed, info, 'abs', t, seq);
      var diff = Math.abs(value - rec.value);
      if (!isNew && info.pose === 'knob' && diff > KNOB_TOGGLE_DELTA) {
        rec.alt = rec.alt ? 0 : 1;
      }
      rec.value = value;
      rec.lastAt = t;
      rec.seq = seq;
      rec.expiry = t + AXIS_HOLD_MS;
      rec.pose = info.pose;
      rec.offset = info.offset || null;
      paw.records.set(ev.id, rec);
      return side;
    }

    // kind === 'rel'
    if (parsed.base === 'jog') {
      var touch = paw.records.get('jog_touch_' + parsed.deck);
      if (touch && touch.down) {
        // Scratch: the touch record owns the pose, jog deltas only flip the
        // frame.  Do not extend the touch beyond its release.
        if (value > 0) touch.scratch = 'a';
        else if (value < 0) touch.scratch = 'b';
        touch.lastDeltaAt = t;
        touch.lastAt = t;
        touch.seq = seq;
        touch.value = value;
        return side;
      }
    }

    var relNew = !rec || rec.kind !== 'rel';
    if (relNew) rec = newRecord(parsed, info, 'rel', t, seq);
    rec.value = value;
    rec.lastAt = t;
    rec.seq = seq;
    rec.expiry = t + AXIS_HOLD_MS;
    rec.pose = info.pose;
    rec.offset = info.offset || null;
    paw.records.set(ev.id, rec);
    return side;
  }

  /** Asset fallback order. Play/Cue and pad_1..pad_8 deliberately have no
   * fallback: if their art is absent the renderer keeps the last visible paw
   * instead of moving it to the jog (or snapping it up). */
  function assetChain(pose) {
    if (pose === 'scratch_a' || pose === 'scratch_b') return [pose, 'jog', 'up'];
    if (pose === 'play' || pose === 'cue') return [pose];
    if (/^pad_[1-8]$/.test(pose)) return [pose];
    return [pose, 'up'];
  }

  /* ------------------------------------------------------------------ */
  /* button glow (Play/Cue and pads)                                     */
  /* ------------------------------------------------------------------ */

  /** Record a press/release in `glow` (id -> item). Other ids are ignored. */
  function setGlow(glow, id, value, now) {
    if (!/^(play|cue)_[12]$/.test(id) && !/^pad_[12]_[1-8]$/.test(id)) return;
    var item = glow[id];
    if (value >= 0.5) {
      glow[id] = { down: true, pressAt: now, until: Infinity };
    } else if (item) {
      item.down = false;
      item.until = Math.max(now, item.pressAt + MIN_BTN_HOLD_MS);
    }
  }

  /** Same safety net as the paws: a lost release stops glowing eventually. */
  function glowLive(item, now) {
    if (!item) return false;
    return item.down ? now - item.pressAt <= MAX_PRESS_MS : now < item.until;
  }

  /* ------------------------------------------------------------------ */
  /* face helpers                                                        */
  /* ------------------------------------------------------------------ */

  /** True while a jog touch is down and has produced a delta recently. */
  function isScratching(state, now, memoryMs) {
    var t = Number.isFinite(now) ? now : 0;
    var memory = Number.isFinite(memoryMs) ? memoryMs : SCRATCH_MEMORY_MS;
    var sides = ['L', 'R'];
    for (var i = 0; i < sides.length; i += 1) {
      var found = false;
      state.paws[sides[i]].records.forEach(function (rec) {
        if (found) return;
        if (rec.kind === 'touch' && rec.down && rec.scratch && t - rec.lastDeltaAt <= memory) {
          found = true;
        }
      });
      if (found) return true;
    }
    return false;
  }

  /* ------------------------------------------------------------------ */
  /* misc                                                                */
  /* ------------------------------------------------------------------ */

  function reset(state) {
    if (!state) return;
    state.paws.L.records.clear();
    state.paws.R.records.clear();
    state.paws.L.lastActivity = -Infinity;
    state.paws.R.lastActivity = -Infinity;
    state.mixerOwner.xfader = null;
    state.mixerOwner.hp_mix = null;
    state.lastActivity = -Infinity;
    state.lastEvent = null;
  }

  /** Compact state dump for ?debug=1 and tests. */
  function snapshot(state, now) {
    var t = Number.isFinite(now) ? now : 0;
    var out = {
      L: poseFor(state, 'L', t),
      R: poseFor(state, 'R', t),
      mixerOwner: { xfader: state.mixerOwner.xfader, hp_mix: state.mixerOwner.hp_mix },
      lastActivity: state.lastActivity,
      lastEvent: state.lastEvent,
    };
    return out;
  }

  return {
    MIN_BTN_HOLD_MS: MIN_BTN_HOLD_MS,
    AXIS_HOLD_MS: AXIS_HOLD_MS,
    KNOB_TOGGLE_DELTA: KNOB_TOGGLE_DELTA,
    SCRATCH_MEMORY_MS: SCRATCH_MEMORY_MS,
    MAX_PRESS_MS: MAX_PRESS_MS,
    CONTROL_TABLE: CONTROL_TABLE,
    setGlow: setGlow,
    glowLive: glowLive,
    parseControl: parseControl,
    assetChain: assetChain,
    createState: createState,
    apply: apply,
    poseFor: poseFor,
    isScratching: isScratching,
    reset: reset,
    snapshot: snapshot,
  };
});
