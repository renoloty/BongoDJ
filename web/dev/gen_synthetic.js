#!/usr/bin/env node
'use strict';

/**
 * gen_synthetic.js — writes web/dev/fixtures/synthetic.jsonl
 *
 * ~60 s of synthetic DDJ-FLX4 traffic that follows the frozen event contract
 * in PLAN.md §4:
 *
 *   {"type":"device","connected":true,"name":"DDJ-FLX4"}          <- line 1
 *   {"type":"ev","t":1234.56,"id":"jog_1","kind":"rel","v":-3,...}  <- every other line
 *
 * Every control ID listed in PLAN.md §4 is exercised at least once.
 * The script is deterministic (seeded PRNG) so re-running it produces the
 * same file.  Only Node built-ins are used.
 */

const fs = require('fs');
const path = require('path');

const OUT_FILE = path.join(__dirname, 'fixtures', 'synthetic.jsonl');

/* ------------------------------------------------------------------ */
/* deterministic PRNG                                                  */
/* ------------------------------------------------------------------ */

let _seed = 0x9e3779b9;
function rnd() {
  _seed |= 0;
  _seed = (_seed + 0x6d2b79f5) | 0;
  let t = Math.imul(_seed ^ (_seed >>> 15), 1 | _seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
function randInt(a, b) {
  return a + Math.floor(rnd() * (b - a + 1));
}

/* ------------------------------------------------------------------ */
/* control table — mirrors PLAN.md §2 (MIDI) + §4 (IDs/kinds)          */
/* ------------------------------------------------------------------ */

// Pad mode base notes and pad-mode button notes (PLAN.md §2).
const PAD_MODE_BASE = {
  hotcue: 0x00,
  beatjump: 0x20,
  sampler: 0x30,
  keyboard: 0x40,
  beatloop: 0x60,
  keyshift: 0x70,
};
const PAD_MODE_NOTE = {
  hotcue: 0x1b,
  beatjump: 0x1e,
  sampler: 0x20,
  keyboard: 0x22,
  beatloop: 0x69,
  keyshift: 0x6b,
};

const SPEC = new Map();
const ALL_IDS = [];

function addSpec(entry) {
  if (SPEC.has(entry.id)) throw new Error(`duplicate control id: ${entry.id}`);
  SPEC.set(entry.id, entry);
  ALL_IDS.push(entry.id);
}

function addDeck(n) {
  const note = 0x90 + (n - 1); // Deck 1 = 90, Deck 2 = 91
  const cc = 0xb0 + (n - 1); // Deck 1 = B0, Deck 2 = B1
  const id = (suffix) => `${suffix}_${n}`;

  addSpec({ id: id('play'), kind: 'btn', group: `deck${n}`, midi: [note, 0x0b] });
  addSpec({ id: id('cue'), kind: 'btn', group: `deck${n}`, midi: [note, 0x0c] });
  addSpec({ id: id('sync'), kind: 'btn', group: `deck${n}`, midi: [note, 0x58] });
  addSpec({ id: id('shift'), kind: 'btn', group: `deck${n}`, midi: [note, 0x3f] });
  addSpec({ id: id('loop_in'), kind: 'btn', group: `deck${n}`, midi: [note, 0x10] });
  addSpec({ id: id('loop_out'), kind: 'btn', group: `deck${n}`, midi: [note, 0x11] });
  addSpec({ id: id('reloop'), kind: 'btn', group: `deck${n}`, midi: [note, 0x4d] });
  addSpec({ id: id('cue_hp'), kind: 'btn', group: `deck${n}`, midi: [note, 0x54] });
  addSpec({
    id: id('padmode'),
    kind: 'btn',
    group: `deck${n}`,
    midi: [note, PAD_MODE_NOTE.hotcue],
    padmode: true,
  });
  addSpec({ id: id('jog_touch'), kind: 'touch', group: `deck${n}`, midi: [note, 0x36] });
  addSpec({ id: id('jog'), kind: 'rel', group: `deck${n}`, midi: [cc, 0x22] });
  addSpec({ id: id('jog_edge'), kind: 'rel', group: `deck${n}`, midi: [cc, 0x21] });
  addSpec({ id: id('tempo'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x00] });
  addSpec({ id: id('trim'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x04] });
  addSpec({ id: id('eq_hi'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x07] });
  addSpec({ id: id('eq_mid'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x0b] });
  addSpec({ id: id('eq_low'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x0f] });
  // Filter CH1/CH2 lives on the mixer channel 0xB6 (PLAN.md §2).
  addSpec({
    id: id('filter'),
    kind: 'abs',
    group: `deck${n}`,
    midi: [0xb6, n === 1 ? 0x17 : 0x18],
  });
  addSpec({ id: id('vol'), kind: 'abs', group: `deck${n}`, midi: [cc, 0x13] });
  addSpec({
    id: id('load'),
    kind: 'btn',
    group: `deck${n}`,
    midi: [0x96, n === 1 ? 0x46 : 0x47],
  });

  const padStatus = n === 1 ? 0x97 : 0x99;
  const padShiftStatus = n === 1 ? 0x98 : 0x9a;
  for (let pad = 1; pad <= 8; pad += 1) {
    addSpec({
      id: `pad_${n}_${pad}`,
      kind: 'btn',
      group: `deck${n}`,
      midi: [padStatus, PAD_MODE_BASE.hotcue + pad - 1],
      pad: { deck: n, index: pad },
      padStatus,
      padShiftStatus,
    });
  }
}

addDeck(1);
addDeck(2);

// Mixer + FX / Browse (global IDs from PLAN.md §4).
addSpec({ id: 'xfader', kind: 'abs', group: 'mixer', midi: [0xb6, 0x1f] });
addSpec({ id: 'hp_mix', kind: 'abs', group: 'mixer', midi: [0xb6, 0x0c] });
addSpec({ id: 'fx_level', kind: 'abs', group: 'fx', midi: [0xb4, 0x02] });
addSpec({ id: 'fx_on', kind: 'btn', group: 'fx', midi: [0x94, 0x47] });
addSpec({ id: 'fx_select', kind: 'btn', group: 'fx', midi: [0x94, 0x63] });
addSpec({ id: 'fx_prev', kind: 'btn', group: 'fx', midi: [0x94, 0x4a] });
addSpec({ id: 'fx_next', kind: 'btn', group: 'fx', midi: [0x94, 0x4b] });
addSpec({ id: 'browse', kind: 'rel', group: 'fx', midi: [0xb6, 0x40] });
addSpec({ id: 'browse_push', kind: 'btn', group: 'fx', midi: [0x96, 0x41] });

// Sanity check: the contract says exactly 65 IDs (28 per deck + 9 global).
if (ALL_IDS.length !== 65) {
  throw new Error(`expected 65 control IDs, built ${ALL_IDS.length}`);
}

/* ------------------------------------------------------------------ */
/* event emission                                                      */
/* ------------------------------------------------------------------ */

const events = [];
let T = 350; // ms; monotonic from helper start

function advance(ms) {
  T += Math.max(1, ms);
}
function rt() {
  return Math.round(T * 100) / 100;
}
function clamp7(v) {
  return Math.max(0, Math.min(127, v));
}
function fmtBytes(bytes) {
  // same shape as the Rust helper: array of byte values
  return bytes.map((b) => b & 0xff);
}
function relByte(delta) {
  // Endless-encoder style relative encoding: +1..+63 forward,
  // 0x7F..0x41 backward.
  const d = Math.max(-63, Math.min(63, Math.round(delta)));
  return d >= 0 ? d : (0x80 + d) & 0x7f;
}

function buildRaw(spec, v, extra) {
  const [status, data1] = spec.midi;
  const mode = extra && extra.mode;
  const shift = !!(extra && extra.shift);

  if (spec.pad) {
    const base = Object.prototype.hasOwnProperty.call(PAD_MODE_BASE, mode)
      ? PAD_MODE_BASE[mode]
      : PAD_MODE_BASE.hotcue;
    const note = base + (spec.pad.index - 1);
    return fmtBytes([shift ? spec.padShiftStatus : spec.padStatus, note, v ? 0x7f : 0x00]);
  }
  if (spec.padmode) {
    const note = Object.prototype.hasOwnProperty.call(PAD_MODE_NOTE, mode)
      ? PAD_MODE_NOTE[mode]
      : PAD_MODE_NOTE.hotcue;
    return fmtBytes([status, note, v ? 0x7f : 0x00]);
  }
  if (spec.kind === 'abs') {
    return fmtBytes([status, data1, clamp7(Math.round(v * 127))]);
  }
  if (spec.kind === 'rel') {
    return fmtBytes([status, data1, relByte(v)]);
  }
  let note = data1;
  if (spec.id.startsWith('jog_touch_') && shift) note = 0x67; // Shift+jog touch
  return fmtBytes([status, note, v ? 0x7f : 0x00]);
}

function emit(id, v, payloadExtra, rawExtra) {
  const spec = SPEC.get(id);
  if (!spec) throw new Error(`unknown control id: ${id}`);
  const ev = { type: 'ev', t: rt(), id, kind: spec.kind, v };
  if (payloadExtra) Object.assign(ev, payloadExtra);
  ev.raw = buildRaw(spec, v, rawExtra || payloadExtra || {});
  events.push(ev);
}

function tap(id, opts = {}) {
  const down = opts.down == null ? 85 : opts.down;
  const gap = opts.gap == null ? 80 : opts.gap;
  emit(id, 1, opts.payload, opts.rawExtra);
  advance(down);
  emit(id, 0, opts.payload, opts.rawExtra);
  advance(gap);
}

/* ------------------------------------------------------------------ */
/* musical state                                                       */
/* ------------------------------------------------------------------ */

const padMode = { 1: 'hotcue', 2: 'hotcue' };
const shiftHeld = { 1: false, 2: false };

function setPadMode(deck, mode) {
  padMode[deck] = mode;
  tap(`padmode_${deck}`, { down: 65, gap: 90, rawExtra: { mode } });
}

function shiftDown(deck) {
  shiftHeld[deck] = true;
  emit(`shift_${deck}`, 1);
  advance(70);
}
function shiftUp(deck) {
  emit(`shift_${deck}`, 0);
  shiftHeld[deck] = false;
  advance(70);
}

function padEvent(deck, index, down) {
  emit(`pad_${deck}_${index}`, down ? 1 : 0, {
    mode: padMode[deck],
    shift: shiftHeld[deck],
  });
}

/**
 * Pad drumming: every event (down or up) is 80–150 ms after the previous one,
 * exactly what WP3 asks for.
 */
function padRoll(deck, sequence) {
  for (const [index, down] of sequence) {
    padEvent(deck, index, down);
    advance(randInt(80, 150));
  }
}

/* ------------------------------------------------------------------ */
/* scenes                                                              */
/* ------------------------------------------------------------------ */

function deckTransport(n) {
  tap(`play_${n}`, { down: 110, gap: 90 });
  tap(`cue_${n}`, { down: 75, gap: 65 });
  tap(`sync_${n}`, { down: 65, gap: 60 });
  tap(`cue_hp_${n}`, { down: 55, gap: 55 });
  tap(`loop_in_${n}`, { down: 60, gap: 55 });
  tap(`loop_out_${n}`, { down: 60, gap: 55 });
  tap(`reloop_${n}`, { down: 60, gap: 60 });
  tap(`load_${n}`, { down: 80, gap: 70 });
}

function sweep(id, from, to, steps, gap, jitter = 5) {
  for (let i = 0; i <= steps; i += 1) {
    const v = from + ((to - from) * i) / steps;
    emit(id, Math.round(v * 1000) / 1000);
    if (i < steps) advance(gap + (rnd() * 2 - 1) * jitter);
  }
}

function scratch(n, bars, gapMin, gapMax) {
  emit(`jog_touch_${n}`, 1, null, { shift: shiftHeld[n] });
  advance(35);
  let direction = 1;
  for (let bar = 0; bar < bars; bar += 1) {
    const pattern = [1, 2, 3, 4, 5, 6, 7, 8, 8, 7, 6, 5, 4, 3, 2, 1];
    for (const magnitude of pattern) {
      emit(`jog_${n}`, direction * magnitude);
      advance(randInt(gapMin, gapMax));
    }
    direction *= -1;
  }
}

function edgeSpin(n) {
  for (const delta of [2, 5, -3, -6, 1, 4, -2]) {
    emit(`jog_edge_${n}`, delta);
    advance(randInt(28, 55));
  }
}

function endScratch(n) {
  emit(`jog_touch_${n}`, 0, null, { shift: shiftHeld[n] });
  advance(60);
}

function deckEqSweep(n) {
  sweep(`eq_hi_${n}`, 0.5, 0.9, 10, 55);
  sweep(`eq_hi_${n}`, 0.9, 0.5, 10, 55);
  sweep(`eq_mid_${n}`, 0.5, 0.72, 8, 60);
  sweep(`eq_mid_${n}`, 0.72, 0.5, 8, 60);
  sweep(`eq_low_${n}`, 0.5, 0.28, 6, 70);
  sweep(`eq_low_${n}`, 0.28, 0.5, 6, 70);
  sweep(`trim_${n}`, 0.5, 0.68, 5, 70);
  sweep(`filter_${n}`, 0.5, 0.94, 8, 60);
  sweep(`filter_${n}`, 0.94, 0.5, 8, 60);
  sweep(`vol_${n}`, 0.78, 0.62, 6, 75);
  sweep(`vol_${n}`, 0.62, 0.82, 6, 75);
  sweep(`tempo_${n}`, 0.5, 0.52, 4, 90);
}

/* ---- 1. Deck 1: buttons, scratch, EQ, crossfader ------------------ */

deckTransport(1);
advance(260);

scratch(1, 2, 30, 55);
edgeSpin(1);
endScratch(1);
advance(220);

deckEqSweep(1);
advance(180);

// Crossfader hard left -> hard right, then HP mix a little.
for (let i = 0; i <= 20; i += 1) {
  emit('xfader', Math.round((i / 20) * 1000) / 1000);
  if (i < 20) advance(randInt(45, 65));
}
advance(180);
sweep('hp_mix', 0.5, 0.2, 8, 55);
sweep('hp_mix', 0.2, 0.5, 8, 55);
advance(150);

/* ---- 2. Deck 1 pads: hotcue rolls, shift layer, mode changes ------ */

setPadMode(1, 'hotcue');
padRoll(1, [
  [1, 1], [2, 1], [3, 1], [1, 0],
  [4, 1], [2, 0], [5, 1], [3, 0],
  [6, 1], [4, 0], [7, 1], [5, 0],
  [8, 1], [6, 0], [7, 0], [8, 0],
]);
advance(140);

shiftDown(1);
padRoll(1, [
  [1, 1], [1, 0], [2, 1], [2, 0],
  [3, 1], [3, 0], [4, 1], [4, 0],
]);
shiftUp(1);
advance(120);

setPadMode(1, 'beatloop');
padRoll(1, [
  [1, 1], [2, 1], [1, 0], [2, 0],
  [3, 1], [4, 1], [3, 0], [4, 0],
]);

setPadMode(1, 'sampler');
padRoll(1, [
  [5, 1], [5, 0], [6, 1], [7, 1],
  [6, 0], [8, 1], [7, 0], [8, 0],
]);

setPadMode(1, 'keyboard');
padRoll(1, [[1, 1], [1, 0], [2, 1], [2, 0]]);
setPadMode(1, 'keyshift');
padRoll(1, [[3, 1], [3, 0]]);
setPadMode(1, 'beatjump');
padRoll(1, [[1, 1], [2, 1], [1, 0], [2, 0]]);
setPadMode(1, 'hotcue');
advance(180);

/* ---- 3. Deck 2: buttons, scratch, EQ, pads ------------------------ */

deckTransport(2);
advance(200);

scratch(2, 2, 30, 55);
edgeSpin(2);
endScratch(2);
advance(180);

deckEqSweep(2);
advance(160);

setPadMode(2, 'hotcue');
padRoll(2, [
  [1, 1], [3, 1], [1, 0], [2, 1],
  [4, 1], [2, 0], [3, 0], [5, 1],
  [4, 0], [6, 1], [5, 0], [7, 1],
  [6, 0], [8, 1], [7, 0], [8, 0],
]);
advance(140);

setPadMode(2, 'sampler');
padRoll(2, [
  [1, 1], [2, 1], [1, 0], [3, 1],
  [2, 0], [4, 1], [3, 0], [4, 0],
]);

shiftDown(2);
padRoll(2, [[5, 1], [5, 0], [6, 1], [6, 0]]);
shiftUp(2);
setPadMode(2, 'hotcue');
advance(160);

/* ---- 4. Beat FX + browse ------------------------------------------ */

tap('fx_select', { down: 70, gap: 80 });
tap('fx_prev', { down: 55, gap: 60 });
tap('fx_next', { down: 55, gap: 60 });
tap('fx_on', { down: 140, gap: 90 });
sweep('fx_level', 0.5, 0.9, 10, 55);
sweep('fx_level', 0.9, 0.5, 10, 55);
advance(120);

for (const delta of [1, 2, 3, 3, -1, -2, 4, -3, 2, -4, 1, -1]) {
  emit('browse', delta);
  advance(randInt(35, 65));
}
tap('browse_push', { down: 70, gap: 80 });
tap('load_2', { down: 70, gap: 70 });
tap('fx_on', { down: 60, gap: 60 });
advance(220);

/* ---- 5. Performance section: alternate decks until ~60 s ---------- */

const PERFORMANCE_MODES = ['hotcue', 'beatloop', 'sampler', 'hotcue', 'beatloop'];
let xfaderValue = 1;
for (let round = 0; round < PERFORMANCE_MODES.length; round += 1) {
  const target = xfaderValue > 0.5 ? 0.1 : 0.9;
  const steps = 10;
  for (let i = 1; i <= steps; i += 1) {
    emit('xfader', Math.round((xfaderValue + ((target - xfaderValue) * i) / steps) * 1000) / 1000);
    advance(randInt(40, 60));
  }
  xfaderValue = target;

  setPadMode(1, PERFORMANCE_MODES[round]);
  padRoll(1, [
    [1, 1], [2, 1], [1, 0], [3, 1],
    [4, 1], [2, 0], [3, 0], [4, 0],
  ]);

  scratch(1, 1, 32, 55);
  endScratch(1);

  setPadMode(2, PERFORMANCE_MODES[(round + 3) % PERFORMANCE_MODES.length]);
  padRoll(2, [
    [5, 1], [6, 1], [5, 0], [7, 1],
    [8, 1], [6, 0], [7, 0], [8, 0],
  ]);

  scratch(2, 1, 32, 55);
  endScratch(2);

  sweep(`eq_hi_${round % 2 === 0 ? 1 : 2}`, 0.6, 0.78, 4, 55);
  sweep(`eq_hi_${round % 2 === 0 ? 1 : 2}`, 0.78, 0.6, 4, 55);
  sweep(`filter_${round % 2 === 0 ? 2 : 1}`, 0.5, 0.85, 5, 55);
  sweep(`filter_${round % 2 === 0 ? 2 : 1}`, 0.85, 0.5, 5, 55);

  advance(randInt(80, 140));
}

/* ---- 6. Outro: stop deck 2, recentre, FX off ---------------------- */

tap('cue_2', { down: 70, gap: 70 });
tap('play_2', { down: 90, gap: 80 });
for (let i = 1; i <= 10; i += 1) {
  emit('xfader', Math.round((xfaderValue + ((0.5 - xfaderValue) * i) / 10) * 1000) / 1000);
  advance(randInt(45, 65));
}
tap('fx_on', { down: 60, gap: 60 });
tap('browse_push', { down: 60, gap: 60 });
advance(400);

/* ------------------------------------------------------------------ */
/* validation + write                                                  */
/* ------------------------------------------------------------------ */

const seen = new Set(events.map((e) => e.id));
const missing = ALL_IDS.filter((id) => !seen.has(id));
const unknown = [...seen].filter((id) => !SPEC.has(id));

let lastT = -Infinity;
for (const ev of events) {
  if (!Number.isFinite(ev.t)) throw new Error(`event without t: ${ev.id}`);
  if (ev.t < lastT) throw new Error(`t not monotonic at ${ev.id}: ${ev.t} < ${lastT}`);
  lastT = ev.t;
  if (!Number.isFinite(ev.v)) throw new Error(`event without numeric v: ${ev.id}`);
  if (!SPEC.get(ev.id)) throw new Error(`unknown id in output: ${ev.id}`);
}

const lines = [
  JSON.stringify({ type: 'device', connected: true, name: 'DDJ-FLX4' }),
  ...events.map((ev) => JSON.stringify(ev)),
];

// Pure JSONL: one JSON object per line, no comment header.

fs.mkdirSync(path.dirname(OUT_FILE), { recursive: true });
const text = `${lines.join('\n')}\n`;
fs.writeFileSync(OUT_FILE, text, 'utf8');

const durationMs = events.length ? events[events.length - 1].t : 0;
const kinds = { btn: 0, touch: 0, abs: 0, rel: 0 };
for (const ev of events) kinds[ev.kind] = (kinds[ev.kind] || 0) + 1;

const relOut = path.relative(process.cwd(), OUT_FILE) || OUT_FILE;
console.log(`[gen] wrote ${relOut} (${Buffer.byteLength(text, 'utf8')} bytes)`);
console.log(`[gen] lines: ${lines.length} (1 device + ${events.length} events)`);
console.log(`[gen] duration: ${(durationMs / 1000).toFixed(2)} s (t=${events[0].t} .. ${durationMs} ms)`);
console.log(
  `[gen] kinds: btn=${kinds.btn} touch=${kinds.touch} abs=${kinds.abs} rel=${kinds.rel}`,
);
console.log(`[gen] control IDs covered: ${seen.size}/${ALL_IDS.length}`);
console.log(`[gen] missing control IDs: [${missing.join(', ')}]`);
console.log(`[gen] unknown control IDs: [${unknown.join(', ')}]`);

if (missing.length || unknown.length) {
  console.error('[gen] FAILED: fixture does not cover the contract');
  process.exit(1);
}
if (durationMs < 45000 || durationMs > 75000) {
  console.error(`[gen] FAILED: duration ${durationMs} ms is not ~60 s`);
  process.exit(1);
}
console.log('[gen] OK');
