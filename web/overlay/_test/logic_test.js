#!/usr/bin/env node
'use strict';

/**
 * Pure logic tests for the paw state machine (no browser).
 *
 *   node web/overlay/_test/logic_test.js
 *
 * Covers the cases required by tasks/WP2_overlay.md:
 *   - scratch on the R paw
 *   - EQ hi on the L paw with the hi offset
 *   - controls outside the simplified mapping are ignored
 *   - 250 ms abs/rel expiry back to "up"
 *   - jog touch priority over a held button
 *   - control -> side / pose mapping
 */

const P = require('../paw.js');

let passed = 0;
let failed = 0;

function check(name, condition, detail) {
  if (condition) {
    passed += 1;
    console.log('  ok  ' + name);
  } else {
    failed += 1;
    console.log('FAIL  ' + name + (detail === undefined ? '' : '  -> ' + JSON.stringify(detail)));
  }
}

function fresh() {
  return P.createState({
    deckOnScreen: { 1: 'R', 2: 'L' },
    channelOnScreen: { 1: 'R', 2: 'L' },
  });
}

function ev(id, kind, v) {
  return { type: 'ev', id, kind, v };
}

function at(state, id, kind, v, t) {
  return P.apply(state, ev(id, kind, v), t);
}

function pose(state, side, t) {
  return P.poseFor(state, side, t);
}

/* ------------------------------------------------------------------ */
console.log('deck / channel side mapping');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  at(s, 'play_2', 'btn', 1, 1000);
  check('play_2 -> L play', pose(s, 'L', 1000).pose === 'play' && pose(s, 'L', 1000).control === 'play_2',
    pose(s, 'L', 1000));
  check('play_2 leaves R up', pose(s, 'R', 1000).pose === 'up', pose(s, 'R', 1000));
}
{
  const s = fresh();
  at(s, 'cue_1', 'btn', 1, 1000);
  check('cue_1 -> R cue', pose(s, 'R', 1000).pose === 'cue' && pose(s, 'R', 1000).control === 'cue_1',
    pose(s, 'R', 1000));
}
{
  const s = fresh();
  at(s, 'eq_mid_2', 'abs', 0.3, 1000);
  check('eq_mid_2 -> L knob', pose(s, 'L', 1000).pose === 'knob_a' && pose(s, 'L', 1000).control === 'eq_mid_2',
    pose(s, 'L', 1000));
}

/* ------------------------------------------------------------------ */
console.log('scratch on R (jog_touch_1 + jog_1)');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  const side = at(s, 'jog_touch_1', 'touch', 1, 1000);
  check('jog_touch_1 assigned to R', side === 'R', side);
  check('touch down -> jog pose', pose(s, 'R', 1000).pose === 'jog', pose(s, 'R', 1000));

  at(s, 'jog_1', 'rel', 5, 1020);
  check('positive delta -> scratch_a', pose(s, 'R', 1020).pose === 'scratch_a', pose(s, 'R', 1020));

  at(s, 'jog_1', 'rel', -3, 1040);
  check('negative delta -> scratch_b', pose(s, 'R', 1040).pose === 'scratch_b', pose(s, 'R', 1040));

  at(s, 'jog_1', 'rel', 0, 1050);
  check('zero delta keeps scratch_b', pose(s, 'R', 1050).pose === 'scratch_b', pose(s, 'R', 1050));

  at(s, 'jog_touch_1', 'touch', 0, 1060);
  check('release -> jog during 80 ms minimum', pose(s, 'R', 1065).pose === 'jog', pose(s, 'R', 1065));
  check('release -> up after minimum', pose(s, 'R', 1081).pose === 'up', pose(s, 'R', 1081));
  check('L paw never moved', pose(s, 'L', 1081).pose === 'up', pose(s, 'L', 1081));
}

/* ------------------------------------------------------------------ */
console.log('EQ hi on L (offset hi, knob_a/knob_b)');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  const side = at(s, 'eq_hi_2', 'abs', 0.7, 2000);
  check('eq_hi_2 assigned to L', side === 'L', side);
  const p0 = pose(s, 'L', 2000);
  check('first value -> knob_a', p0.pose === 'knob_a', p0);
  check('offset is hi', p0.offset === 'hi', p0);
  check('control is eq_hi_2', p0.control === 'eq_hi_2', p0);

  at(s, 'eq_hi_2', 'abs', 0.71, 2020);
  check('change <= 0.02 keeps knob_a', pose(s, 'L', 2020).pose === 'knob_a', pose(s, 'L', 2020));

  at(s, 'eq_hi_2', 'abs', 0.76, 2040);
  check('change > 0.02 flips to knob_b', pose(s, 'L', 2040).pose === 'knob_b', pose(s, 'L', 2040));

  check('still knob_b at 249 ms', pose(s, 'L', 2289).pose === 'knob_b', pose(s, 'L', 2289));
  check('up at 250 ms', pose(s, 'L', 2290).pose === 'up', pose(s, 'L', 2290));
}
{
  const s = fresh();
  at(s, 'eq_mid_2', 'abs', 0.4, 1000);
  const mid = pose(s, 'L', 1000);
  check('eq_mid_2 offset is null (drawn at MID)', mid.pose === 'knob_a' && mid.offset === null, mid);
}
{
  const s = fresh();
  at(s, 'eq_low_2', 'abs', 0.4, 1000);
  check('eq_low_2 offset is low', pose(s, 'L', 1000).offset === 'low', pose(s, 'L', 1000));
}
{
  const s = fresh();
  at(s, 'trim_1', 'abs', 0.4, 1000);
  check('trim_1 is ignored (simplified mapping)', pose(s, 'R', 1000).pose === 'up', pose(s, 'R', 1000));
}
{
  const s = fresh();
  at(s, 'filter_2', 'abs', 0.4, 1000);
  check('filter_2 -> L knob with filter offset',
    pose(s, 'L', 1000).pose === 'knob_a' && pose(s, 'L', 1000).offset === 'filter', pose(s, 'L', 1000));
}

/* ------------------------------------------------------------------ */
console.log('simplified mapping: removed controls are ignored');
/* ------------------------------------------------------------------ */
for (const [id, kind, v] of [
  ['xfader', 'abs', 0.3], ['hp_mix', 'abs', 0.2], ['vol_1', 'abs', 0.5], ['vol_2', 'abs', 0.5],
  ['tempo_1', 'abs', 0.4], ['trim_2', 'abs', 0.4], ['sync_1', 'btn', 1], ['shift_2', 'btn', 1],
  ['loop_in_1', 'btn', 1], ['reloop_2', 'btn', 1], ['cue_hp_1', 'btn', 1], ['padmode_2', 'btn', 1],
  ['load_1', 'btn', 1], ['fx_on', 'btn', 1],
  ['fx_level', 'abs', 0.4], ['browse', 'rel', 2], ['browse_push', 'btn', 1],
]) {
  const s = fresh();
  at(s, id, kind, v, 1000);
  check(id + ' ignored', pose(s, 'L', 1000).pose === 'up' && pose(s, 'R', 1000).pose === 'up',
    { L: pose(s, 'L', 1000), R: pose(s, 'R', 1000) });
}

/* ------------------------------------------------------------------ */
console.log('priority: jog touch > held button > abs/rel');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  at(s, 'play_1', 'btn', 1, 1000);
  at(s, 'jog_touch_1', 'touch', 1, 1100);
  at(s, 'jog_1', 'rel', 2, 1110);
  check('scratch beats held play button', pose(s, 'R', 1110).pose === 'scratch_a', pose(s, 'R', 1110));
  at(s, 'jog_touch_1', 'touch', 0, 1120);
  check('after touch release pose stays jog (80 ms tail)', pose(s, 'R', 1125).pose === 'jog', pose(s, 'R', 1125));
  check('held button wins once the touch tail ends', pose(s, 'R', 1181).control === 'play_1', pose(s, 'R', 1181));
}
{
  const s = fresh();
  at(s, 'eq_hi_1', 'abs', 0.5, 3000);
  at(s, 'eq_hi_1', 'abs', 0.8, 3050); // knob_b
  at(s, 'jog_touch_1', 'touch', 1, 3100);
  at(s, 'jog_1', 'rel', 4, 3120);
  check('scratch beats recent EQ', pose(s, 'R', 3120).pose === 'scratch_a', pose(s, 'R', 3120));
  at(s, 'jog_touch_1', 'touch', 0, 3150);
  check('touch min-hold still jog', pose(s, 'R', 3170).pose === 'jog', pose(s, 'R', 3170));
  check('EQ returns after touch hold ends', pose(s, 'R', 3200).pose === 'knob_b', pose(s, 'R', 3200));
  check('EQ returns with hi offset', pose(s, 'R', 3200).offset === 'hi', pose(s, 'R', 3200));
  check('EQ expires 250 ms after its last event', pose(s, 'R', 3300).pose === 'up', pose(s, 'R', 3300));
}

/* ------------------------------------------------------------------ */
console.log('button minimum hold');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  at(s, 'play_1', 'btn', 1, 1000);
  at(s, 'play_1', 'btn', 0, 1010);
  check('short tap visible at 79 ms', pose(s, 'R', 1079).pose === 'play', pose(s, 'R', 1079));
  check('short tap gone at 80 ms', pose(s, 'R', 1080).pose === 'up', pose(s, 'R', 1080));
}

/* ------------------------------------------------------------------ */
console.log('control -> side / pose table');
/* ------------------------------------------------------------------ */
{
  const cases = [
    ['play_1', 'btn', 1, 'R', 'play', null],
    ['cue_2', 'btn', 1, 'L', 'cue', null],
    ['jog_touch_2', 'touch', 1, 'L', 'jog', null],
    ['jog_1', 'rel', 3, 'R', 'jog', null],
    ['jog_edge_2', 'rel', 3, 'L', 'jog', null],
    ['eq_hi_2', 'abs', 0.4, 'L', 'knob_a', 'hi'],
    ['eq_mid_1', 'abs', 0.4, 'R', 'knob_a', null],
    ['eq_low_1', 'abs', 0.4, 'R', 'knob_a', 'low'],
    ['filter_1', 'abs', 0.4, 'R', 'knob_a', 'filter'],
  ];

  for (const [id, kind, v, wantSide, wantPose, wantOffset] of cases) {
    const s = fresh();
    const side = at(s, id, kind, v, 1000);
    const p = pose(s, wantSide, 1000);
    const other = wantSide === 'L' ? 'R' : 'L';
    const ok =
      side === wantSide &&
      p.pose === wantPose &&
      p.offset === wantOffset &&
      p.control === id &&
      pose(s, other, 1000).pose === 'up';
    check(id + ' -> ' + wantSide + ' ' + wantPose + (wantOffset ? ' (' + wantOffset + ')' : ''), ok, {
      side,
      pose: p,
      other: pose(s, other, 1000),
    });
  }
}

/* ------------------------------------------------------------------ */
console.log('unknown ids + reset');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  check('unknown id ignored', P.apply(s, ev('nope_1', 'abs', 0.5), 1000) === null);
  check('out-of-range pad ignored', P.apply(s, ev('pad_1_9', 'btn', 1), 1000) === null);
  check('out-of-range deck ignored', P.apply(s, ev('play_3', 'btn', 1), 1000) === null);
  check('unknown kind ignored', P.apply(s, ev('play_1', 'wat', 1), 1000) === null);
  check('non-numeric value ignored', P.apply(s, ev('play_1', 'btn', 'x'), 1000) === null);
  check('state stays up', pose(s, 'L', 1000).pose === 'up' && pose(s, 'R', 1000).pose === 'up');

  at(s, 'jog_touch_1', 'touch', 1, 1000);
  P.reset(s);
  check('reset puts both paws up', pose(s, 'L', 1000).pose === 'up' && pose(s, 'R', 1000).pose === 'up');
}

/* ------------------------------------------------------------------ */
console.log('Play/Cue dedicated poses + missing-art fallback');
/* ------------------------------------------------------------------ */
{
  const s = fresh();
  at(s, 'eq_mid_2', 'abs', 0.4, 900);
  at(s, 'play_2', 'btn', 1, 1000);
  check('held Play uses play, never jog', pose(s, 'L', 1000).pose === 'play', pose(s, 'L', 1000));
  check('Play asset exists when supplied', P.assetChain(pose(s, 'L', 1000).pose)[0] === 'play');
  check('missing Play art does not fall back to jog/up', P.assetChain('play').length === 1 && P.assetChain('play')[0] === 'play');
  at(s, 'jog_touch_2', 'touch', 1, 1010);
  check('jog touch still beats held Play', pose(s, 'L', 1010).pose === 'jog', pose(s, 'L', 1010));
  at(s, 'jog_touch_2', 'touch', 0, 1020);
  check('Play returns after jog touch tail', pose(s, 'L', 1110).pose === 'play', pose(s, 'L', 1110));
  at(s, 'play_2', 'btn', 0, 1120);
  at(s, 'cue_2', 'btn', 1, 1130);
  check('Cue uses cue, never jog', pose(s, 'L', 1130).pose === 'cue', pose(s, 'L', 1130));
  check('missing Cue art does not fall back to jog/up', P.assetChain('cue').length === 1 && P.assetChain('cue')[0] === 'cue');
}

/* ------------------------------------------------------------------ */
console.log('WP14 pads: 8 pads, 2 decks, hold/release, min hold, jog priority');
/* ------------------------------------------------------------------ */
{
  const parsed = P.parseControl('pad_2_5');
  check('parseControl pad_2_5 keeps base/deck/pad',
    parsed && parsed.base === 'pad' && parsed.deck === '2' && parsed.pad === 5, parsed);
  check('CONTROL_TABLE maps pad onto the deck owner',
    P.CONTROL_TABLE.pad && P.CONTROL_TABLE.pad.owner === 'deck', P.CONTROL_TABLE.pad);

  let allPadsOk = true;
  const bad = [];
  for (let n = 1; n <= 8; n += 1) {
    for (const [deck, side] of [['1', 'R'], ['2', 'L']]) {
      const s = fresh();
      const id = 'pad_' + deck + '_' + n;
      const assigned = at(s, id, 'btn', 1, 1000);
      const p = pose(s, side, 1000);
      const other = side === 'L' ? 'R' : 'L';
      const ok =
        assigned === side &&
        p.pose === 'pad_' + n &&
        p.control === id &&
        pose(s, other, 1000).pose === 'up';
      if (!ok) {
        allPadsOk = false;
        bad.push({ id, side, assigned, pose: p, other: pose(s, other, 1000) });
      }
    }
  }
  check('all 8 pads on both decks -> pad_<n> on the deck side', allPadsOk, bad);

  let chainsOk = true;
  for (let n = 1; n <= 8; n += 1) {
    const chain = P.assetChain('pad_' + n);
    if (chain.length !== 1 || chain[0] !== 'pad_' + n) chainsOk = false;
  }
  check('missing pad art has no fallback for any of pad_1..pad_8', chainsOk);
  check('pad_3 asset chain is exactly [pad_3]', JSON.stringify(P.assetChain('pad_3')) === JSON.stringify(['pad_3']), P.assetChain('pad_3'));
}
{
  const s = fresh();
  at(s, 'pad_1_2', 'btn', 1, 1000);
  at(s, 'pad_1_5', 'btn', 1, 1010);
  check('two held pads on one deck: last pressed wins the paw',
    pose(s, 'R', 1010).pose === 'pad_5' && pose(s, 'R', 1010).control === 'pad_1_5', pose(s, 'R', 1010));
  at(s, 'pad_1_5', 'btn', 0, 1020);
  check('released pad stays visible during its 80 ms minimum hold', pose(s, 'R', 1089).pose === 'pad_5', pose(s, 'R', 1089));
  check('releasing the latest pad returns to the still-held pad',
    pose(s, 'R', 1090).pose === 'pad_2' && pose(s, 'R', 1090).control === 'pad_1_2', pose(s, 'R', 1090));
  at(s, 'pad_1_2', 'btn', 0, 1090);
  check('releasing the last pad leaves the paw up', pose(s, 'R', 1090).pose === 'up', pose(s, 'R', 1090));
}
{
  const s = fresh();
  at(s, 'pad_1_7', 'btn', 1, 2000);
  at(s, 'pad_1_7', 'btn', 0, 2010);
  check('short pad tap visible at 79 ms', pose(s, 'R', 2079).pose === 'pad_7', pose(s, 'R', 2079));
  check('short pad tap gone at 80 ms', pose(s, 'R', 2080).pose === 'up', pose(s, 'R', 2080));
}
{
  const s = fresh();
  at(s, 'pad_1_1', 'btn', 1, 3000);
  at(s, 'pad_2_8', 'btn', 1, 3000);
  check('pads on both decks can be held at once',
    pose(s, 'R', 3000).pose === 'pad_1' && pose(s, 'L', 3000).pose === 'pad_8',
    { L: pose(s, 'L', 3000), R: pose(s, 'R', 3000) });
}
{
  const s = fresh();
  at(s, 'pad_1_3', 'btn', 1, 4000);
  at(s, 'jog_touch_1', 'touch', 1, 4010);
  at(s, 'jog_1', 'rel', 2, 4020);
  check('jog touch still beats a held pad', pose(s, 'R', 4020).pose === 'scratch_a', pose(s, 'R', 4020));
  at(s, 'jog_touch_1', 'touch', 0, 4030);
  check('pad returns after the touch tail', pose(s, 'R', 4120).pose === 'pad_3', pose(s, 'R', 4120));
}

/* ------------------------------------------------------------------ */
console.log('WP14 fixes: optional pad art, release order, glow MAX_PRESS');
/* ------------------------------------------------------------------ */
{
  const A = require('../assets.js');
  const optional = A.names().filter((n) => A.isOptionalAsset(n));
  check('optional assets are exactly pad_glow + 16 pad paws',
    optional.length === 17 && optional.includes('pad_glow') &&
    optional.includes('paw_L_pad_1') && optional.includes('paw_R_pad_8'), optional);
  check('other images stay required',
    ['deck_base', 'btn_glow', 'paw_L_up', 'paw_R_play', 'paw_L_pad_9', 'pad_1'].every((n) => !A.isOptionalAsset(n)));
}
{
  const s = fresh();
  at(s, 'pad_1_2', 'btn', 1, 1000);
  at(s, 'pad_1_5', 'btn', 1, 1010);
  at(s, 'pad_1_2', 'btn', 0, 1020);
  check('releasing the older pad inside 80 ms keeps the paw on pad 5',
    pose(s, 'R', 1020).pose === 'pad_5' && pose(s, 'R', 1079).pose === 'pad_5' &&
    pose(s, 'R', 2000).pose === 'pad_5', pose(s, 'R', 1020));
}
{
  const s = fresh();
  at(s, 'play_1', 'btn', 1, 1000);
  at(s, 'cue_1', 'btn', 1, 1010);
  at(s, 'play_1', 'btn', 0, 1020);
  check('releasing Play does not pull the paw back from a held Cue', pose(s, 'R', 1020).pose === 'cue', pose(s, 'R', 1020));
}
{
  const s = fresh();
  at(s, 'jog_touch_1', 'touch', 1, 1000);
  at(s, 'pad_1_3', 'btn', 1, 1010);
  at(s, 'jog_touch_1', 'touch', 0, 1020);
  check('released touch still holds 80 ms, then the newer pad shows',
    pose(s, 'R', 1079).pose === 'jog' && pose(s, 'R', 1080).pose === 'pad_3', pose(s, 'R', 1080));
}
{
  const glow = {};
  P.setGlow(glow, 'pad_1_1', 1, 1000);
  P.setGlow(glow, 'play_2', 1, 1000);
  P.setGlow(glow, 'eq_hi_1', 1, 1000);
  check('glow tracks only Play/Cue/pads', Object.keys(glow).sort().join() === 'pad_1_1,play_2', glow);
  check('held glow stays on up to MAX_PRESS 60 s',
    P.MAX_PRESS_MS === 60000 && P.glowLive(glow.pad_1_1, 61000) && P.glowLive(glow.play_2, 61000));
  check('lost release: glow goes off after 60 s',
    !P.glowLive(glow.pad_1_1, 61001) && !P.glowLive(glow.play_2, 61001));
  P.setGlow(glow, 'pad_1_1', 1, 70000);
  check('a new press relights a stale glow', P.glowLive(glow.pad_1_1, 70000));
  P.setGlow(glow, 'pad_1_1', 0, 70010);
  check('quick tap glow lasts 80 ms',
    P.glowLive(glow.pad_1_1, 70079) && !P.glowLive(glow.pad_1_1, 70080));
}

/* ------------------------------------------------------------------ */
console.log('head bob: idle, music, limits, timeout and audio loss');
/* ------------------------------------------------------------------ */
{
  const B = require('../bob.js');
  const head = { nodPx: 10, tiltDeg: 4 };
  check('head URL pin parses', B.parseHeadPin('off') === 'off' && B.parseHeadPin('idle') === 'idle' && B.parseHeadPin('music') === 'music');
  check('bad head pin is unpinned; helper default idle', B.parseHeadPin('bad') === null && B.modeFrom(undefined) === 'idle');
  const idle = B.createState('idle');
  let maxDy = 0;
  let maxTilt = 0;
  let moving = false;
  let first = null;
  for (let t = 0; t <= 7000; t += 50) {
    const p = B.update(idle, t, head);
    if (!first) first = { dy: p.dy, theta: p.theta };
    if (Math.abs(p.dy - first.dy) > 0.01) moving = true;
    maxDy = Math.max(maxDy, Math.abs(p.dy));
    maxTilt = Math.max(maxTilt, Math.abs(p.theta) * 180 / Math.PI);
  }
  check('idle breathes continuously', moving);
  check('idle nod uses the stronger 50% waveform and stays in its hard cap', maxDy <= 5.001 && maxDy <= 30, maxDy);
  check('idle tilt uses the stronger 50% waveform and stays in its hard cap', maxTilt <= 2.001 && maxTilt <= 8, maxTilt);

  const music = B.createState('music');
  B.update(music, 0, head);
  B.beat(music, { bpm: 120, conf: 1, phase: 0 }, 0);
  B.update(music, 35, head);
  const attack = { ...B.update(music, 70, head) };
  check('music attacks down in about 70 ms', attack.dy > 7.5, attack.dy);
  const release = B.update(music, 370, head);
  check('music eases back during 60% of beat interval', release.dy < attack.dy * 0.2, release.dy);
  check('music respects absolute nod limit', attack.dy <= 10 && attack.dy >= -10);
  B.beat(music, { bpm: 120, conf: 1, phase: 0 }, 500);
  const nextBar = { ...B.update(music, 570, head) };
  check('strong beats alternate head tilt by bar', attack.theta * nextBar.theta < 0, { first: attack.theta, next: nextBar.theta });
  for (let t = 2600; t <= 3600; t += 50) B.update(music, t, head);
  const stale = { ...music.pose };
  check('lost beat >2 s smoothly returns to idle amplitude', Math.abs(stale.dy) <= 5.001, stale.dy);
  B.setMode(music, 'music', 3200);
  B.beat(music, { bpm: 128, conf: 1, phase: 0 }, 3200);
  B.setAudio(music, false);
  const silent = B.update(music, 3500, head);
  check('audio.active=false also returns to idle', Math.abs(silent.dy) <= 5.001, silent.dy);
  B.setMode(music, 'off', 3600);
  for (let t = 3610; t < 4500; t += 20) B.update(music, t, head);
  check('off settles to zero', Math.abs(music.pose.dy) < 0.001 && Math.abs(music.pose.theta) < 0.001, music.pose);
}

/* ------------------------------------------------------------------ */
console.log('head bob: WP11 strength 0..3, confidence floor, smoothing and hard caps');
/* ------------------------------------------------------------------ */
{
  const B = require('../bob.js');
  const head = { nodPx: 6, tiltDeg: 2.5 };
  check('strength URL pins accept 0..3 and reject invalid values',
    B.parseStrengthPin('0') === 0 && B.parseStrengthPin('1.25') === 1.25 && B.parseStrengthPin('3') === 3 &&
    B.parseStrengthPin('') === null && B.parseStrengthPin('-1') === null && B.parseStrengthPin('3.1') === null &&
    B.parseStrengthPin('NaN') === null && B.parseStrengthPin(null) === null);

  const idleZero = B.createState('idle');
  B.setStrengths(idleZero, 0, 1, 0, true);
  let idleZeroMoving = false;
  for (let t = 0; t <= 7000; t += 25) {
    const p = B.update(idleZero, t, head);
    if (p.dy !== 0 || p.theta !== 0) idleZeroMoving = true;
  }
  check('idle strength 0 means perfectly still', !idleZeroMoving);

  function attackAt(strength, conf = 1) {
    const state = B.createState('music');
    B.setStrengths(state, 1, strength, 0, true);
    B.beat(state, { bpm: 120, conf, phase: 0 }, 0);
    B.update(state, 35, head);
    return { state, pose: { ...B.update(state, 70, head) } };
  }
  const zero = attackAt(0);
  check('music strength 0 means no music nod', zero.pose.dy === 0 && zero.pose.theta === 0, zero.pose);
  const normal = attackAt(1);
  const double = attackAt(2);
  const triple = attackAt(3);
  check('music strength 2 doubles the strength 1 attack amplitude',
    Math.abs(double.pose.dy - 2 * normal.pose.dy) < 1e-9 &&
    Math.abs(double.pose.theta - 2 * normal.pose.theta) < 1e-9,
    { normal: normal.pose, double: double.pose });
  check('music strength 3 triples amplitude and respects 3x nod / 2x tilt caps',
    Math.abs(triple.pose.dy - 3 * normal.pose.dy) < 1e-9 &&
    Math.abs(triple.pose.dy) <= 18 && Math.abs(triple.pose.theta) <= 5 * Math.PI / 180,
    triple.pose);
  check('strength 2 stays within hard nod/tilt caps',
    Math.abs(double.pose.dy) <= 12 && Math.abs(double.pose.theta) <= 5 * Math.PI / 180,
    double.pose);
  for (let beatAt = 500; beatAt < 5000; beatAt += 500) {
    B.beat(double.state, { bpm: 120, conf: 1, phase: 0 }, beatAt);
    for (let t = beatAt; t <= beatAt + 490; t += 10) {
      const p = B.update(double.state, t, head);
      check('hard cap holds at ' + t, Math.abs(p.dy) <= 12.000001 && Math.abs(p.theta) <= 5 * Math.PI / 180 + 1e-9);
    }
  }

  check('confEff follows the formula, rises with strength, and has a 0.6 beat floor',
    Math.abs(B.confEff(0.4, 1) - 0.64) < 1e-12 && B.confEff(0.4, 2) > B.confEff(0.4, 1.5) &&
    B.confEff(0.4, 1.5) > B.confEff(0.4, 1) && B.confEff(0.02, 1.55) === 0.6 && B.confEff(0, 3) === 0.6,
    [B.confEff(0.4, 1), B.confEff(0.4, 1.5), B.confEff(0.4, 2), B.confEff(0.02, 1.55)]);

  const smooth = B.createState('idle');
  B.setStrengths(smooth, 2, 0, 1000);
  B.update(smooth, 1000, head);
  const smoothStart = smooth.idleStrength;
  B.update(smooth, 1100, head);
  const smoothMid = smooth.idleStrength;
  B.update(smooth, 1200, head);
  check('strength changes interpolate over about 200 ms',
    smoothStart === 1 && Math.abs(smoothMid - 1.5) < 1e-9 && smooth.idleStrength === 2 && smooth.musicStrength === 0,
    { smoothStart, smoothMid, idle: smooth.idleStrength, music: smooth.musicStrength });

  const hopping = attackAt(1.6);
  let sawOvershoot = false;
  for (let t = 240; t <= 390; t += 5) {
    if (B.update(hopping.state, t, head).dy < -0.01) sawOvershoot = true;
  }
  check('music strength >=1.3 adds a small upward return hop', sawOvershoot);
}

/* ------------------------------------------------------------------ */
console.log('white background precedence (URL pin > helper > default)');
/* ------------------------------------------------------------------ */
{
  const B = require('../bgwhite.js');

  check('?white=1 pins on', B.parseWhite('1') === true, B.parseWhite('1'));
  check('?white=0 pins off', B.parseWhite('0') === false, B.parseWhite('0'));
  check('missing ?white leaves no pin', B.parseWhite(null) === null && B.parseWhite(undefined) === null);
  check('invalid ?white leaves no pin', B.parseWhite('yes') === null, B.parseWhite('yes'));

  check('URL pin 1 beats helper false', B.resolveBgWhite(true, false) === true);
  check('URL pin 0 beats helper true', B.resolveBgWhite(false, true) === false);
  check('no pin follows helper true', B.resolveBgWhite(null, true) === true);
  check('no pin follows helper false', B.resolveBgWhite(null, false) === false);
  check('no pin + missing helper defaults off', B.resolveBgWhite(null, undefined) === false);
  check('helper value boolean true', B.fromBool(true) === true && B.fromBool(false) === false && B.fromBool(undefined) === false);
}

/* ------------------------------------------------------------------ */
console.log('bg style: ?white=0|1|card|sticker + helper bgStyle');
/* ------------------------------------------------------------------ */
{
  const B = require('../bgwhite.js');

  check('?white=0 pins off', JSON.stringify(B.parseWhitePin('0')) === JSON.stringify({ on: false, style: null }), B.parseWhitePin('0'));
  check('?white=1 pins on without style', JSON.stringify(B.parseWhitePin('1')) === JSON.stringify({ on: true, style: null }), B.parseWhitePin('1'));
  check('?white=card pins on + card', JSON.stringify(B.parseWhitePin('card')) === JSON.stringify({ on: true, style: 'card' }), B.parseWhitePin('card'));
  check('?white=sticker pins on + sticker', JSON.stringify(B.parseWhitePin('sticker')) === JSON.stringify({ on: true, style: 'sticker' }), B.parseWhitePin('sticker'));
  check('missing ?white leaves no pin', B.parseWhitePin(null) === null && B.parseWhitePin(undefined) === null);
  check('invalid ?white leaves no pin', B.parseWhitePin('yes') === null && B.parseWhitePin('card2') === null);
  check('legacy parseWhite accepts card/sticker', B.parseWhite('card') === true && B.parseWhite('sticker') === true && B.parseWhite('0') === false);
  check('styleFrom defaults to sticker', B.styleFrom('card') === 'card' && B.styleFrom('sticker') === 'sticker' && B.styleFrom('bad') === 'sticker' && B.styleFrom(undefined) === 'sticker');

  const noPin = null;
  let r = B.resolveWhite(noPin, { bgWhite: true, bgStyle: 'card' });
  check('no pin + helper true/card', r.on === true && r.style === 'card', r);
  r = B.resolveWhite(noPin, { bgWhite: false, bgStyle: 'card' });
  check('no pin + helper false/card keeps off + style', r.on === false && r.style === 'card', r);
  r = B.resolveWhite(noPin, undefined);
  check('no pin + missing helper -> off/sticker', r.on === false && r.style === 'sticker', r);
  r = B.resolveWhite(noPin, { bgWhite: true, bgStyle: 'weird' });
  check('invalid helper style defaults sticker', r.on === true && r.style === 'sticker', r);

  r = B.resolveWhite(B.parseWhitePin('0'), { bgWhite: true, bgStyle: 'card' });
  check('pin 0 beats helper true/card', r.on === false, r);
  r = B.resolveWhite(B.parseWhitePin('card'), { bgWhite: false, bgStyle: 'sticker' });
  check('pin card turns on with card even if helper off', r.on === true && r.style === 'card', r);
  r = B.resolveWhite(B.parseWhitePin('sticker'), { bgWhite: true, bgStyle: 'card' });
  check('pin sticker overrides helper style', r.on === true && r.style === 'sticker', r);
  r = B.resolveWhite(B.parseWhitePin('1'), { bgWhite: false, bgStyle: 'card' });
  check('pin 1 turns on with helper style card', r.on === true && r.style === 'card', r);
  r = B.resolveWhite(B.parseWhitePin('1'), { bgWhite: true, bgStyle: 'sticker' });
  check('pin 1 turns on with helper style sticker', r.on === true && r.style === 'sticker', r);
  r = B.resolveWhite(B.parseWhitePin('1'), undefined);
  check('pin 1 + missing helper -> on/sticker', r.on === true && r.style === 'sticker', r);
}

/* ------------------------------------------------------------------ */
console.log('WP12 character skins: merge, asset URLs and pin priority');
/* ------------------------------------------------------------------ */
{
  const A = require('../assets.js');
  const base = {
    canvas: [1600, 900],
    layers: ['@head', 'desk', '@moving', '@buttons', '@paws'],
    jogs: { L: { cx: 494.5, cy: 599.5 }, R: { cx: 1035, cy: 679 } },
    head: { pivot: [800, 501], nodPx: 6, tiltDeg: 2.5 },
    deckOnScreen: { 1: 'R', 2: 'L' },
  };
  const child = {
    extends: 'default',
    title: 'Hu Tao',
    files: ['cat_body', 'face_idle', 'face_blink', 'face_vibe', 'face_hype', 'bg_white_sticker'],
    head: { pivot: [800, 501], nodPx: 6, tiltDeg: 2.5, clip: [[0, 0], [1600, 0], [1600, 637], [0, 410]] },
  };
  const merged = A.mergeSkin(child, base);
  check('mergeSkin keeps default top-level keys the child does not override',
    merged.canvas[0] === 1600 && merged.layers.length === 5 && merged.jogs.R.cx === 1035 &&
    merged.deckOnScreen['1'] === 'R');
  check('mergeSkin replaces overridden top-level keys shallowly (head.clip replaces head)',
    merged.head.clip.length === 4 && merged.head.pivot[0] === 800 &&
    Object.keys(merged).every((key) => key in base || key in child));
  check('mergeSkin on non-extending JSON does not inherit default',
    A.mergeSkin({ canvas: [800, 450] }, base).canvas[0] === 800 &&
    A.mergeSkin({ canvas: [800, 450] }, base).layers === undefined);

  const names = A.names();
  check('legacy names() still lists the known skin images',
    names.includes('cat_body') && names.includes('paw_L_knob_filter') && names.includes('bg_white_sticker'));
  const legacy = A.list('default');
  check('legacy list() still returns every asset under the skin folder',
    legacy.length === names.length && legacy.every((e) => e.url === '/skins/default/' + e.name + '.png') &&
    JSON.stringify(A.urls('default')) === JSON.stringify(legacy.map((e) => e.url)));

  const entries = A.list('hutao', child);
  const byName = Object.fromEntries(entries.map((e) => [e.name, e.url]));
  check('child skin listed Files load from the child folder',
    byName.cat_body === '/skins/hutao/cat_body.png' &&
    byName.face_idle === '/skins/hutao/face_idle.png' &&
    byName.bg_white_sticker === '/skins/hutao/bg_white_sticker.png');
  check('images not in files fall back to /skins/default/',
    byName.desk === '/skins/default/desk.png' &&
    byName.paw_L_up === '/skins/default/paw_L_up.png' &&
    byName.bg_white_card === '/skins/default/bg_white_card.png' &&
    byName.deck_base === '/skins/default/deck_base.png');
  check('child asset list keeps the full manifest size', entries.length === names.length);
  check('a non-extending skin loads every image from its own folder',
    A.list('custom', { canvas: [1600, 900] }).every((e) => e.url === '/skins/custom/' + e.name + '.png'));
  check('skinJsonUrl points at the skin folder', A.skinJsonUrl('miku') === '/skins/miku/skin.json');

  check('?skin= pin accepts valid ids only',
    A.parseSkinPin('miku') === 'miku' && A.parseSkinPin('hutao') === 'hutao' &&
    A.parseSkinPin(null) === null && A.parseSkinPin('') === null &&
    A.parseSkinPin('../default') === null && A.parseSkinPin('bad name') === null);
  check('URL skin pin beats helper settings.skin',
    A.resolveSkin('hutao', 'miku') === 'hutao' && A.resolveSkin('default', 'cheems') === 'default');
  check('without a pin the helper skin is used, default when missing/invalid',
    A.resolveSkin(null, 'miku') === 'miku' && A.resolveSkin(null, { skin: 'cheems' }) === 'cheems' &&
    A.resolveSkin(null, undefined) === 'default' && A.resolveSkin(null, 'bad!') === 'default');
  check('skinFrom defaults to default',
    A.skinFrom('default') === 'default' && A.skinFrom('miku') === 'miku' && A.skinFrom('nope!') === 'default');
}

/* ------------------------------------------------------------------ */
console.log('');
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
