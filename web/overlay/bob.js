'use strict';

/**
 * BongoDJ head bob — deterministic, DOM-free animation logic (UMD).
 * Times are milliseconds. update() reuses state.pose, so the render loop does
 * not allocate a new object every frame.
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.BongoBob = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  var MODES = { off: true, idle: true, music: true };
  var TAU = Math.PI * 2;

  function clamp(v, lo, hi) {
    return v < lo ? lo : v > hi ? hi : v;
  }

  function parseHeadPin(value) {
    return MODES[value] ? value : null;
  }

  function modeFrom(value) {
    return MODES[value] ? value : 'idle';
  }

  function parseStrengthPin(value) {
    if (value === null || value === undefined || String(value).trim() === '') return null;
    var parsed = Number(value);
    return Number.isFinite(parsed) && parsed >= 0 && parsed <= 3 ? parsed : null;
  }

  function strengthFrom(value, fallback) {
    var parsed = Number(value);
    if (Number.isFinite(parsed) && parsed >= 0 && parsed <= 3) return parsed;
    return Number.isFinite(fallback) ? clamp(fallback, 0, 3) : 1;
  }

  // A higher exponent makes uncertain beats more visible. The separate
  // strength multiplier controls amplitude (and is zero at strength=0).
  function confEff(conf, strength) {
    var c = clamp(Number(conf) || 0, 0, 1);
    return Math.max(0.6, 1 - Math.pow(1 - c, 1 + strengthFrom(strength, 1)));
  }

  function createState(mode) {
    return {
      mode: modeFrom(mode),
      audioActive: true,
      lastAt: 0,
      lastBeatAt: -Infinity,
      bpm: 124,
      conf: 0,
      phase: 0,
      beatCount: 0,
      tiltDir: 1,
      idleStrength: 1,
      musicStrength: 1,
      idleStrengthTarget: 1,
      musicStrengthTarget: 1,
      idleStrengthFrom: 1,
      musicStrengthFrom: 1,
      strengthsAt: 0,
      pose: { dy: 0, theta: 0 },
    };
  }

  function setMode(state, mode, now) {
    var next = modeFrom(mode);
    if (state.mode !== next) {
      state.mode = next;
      if (next !== 'music') state.lastBeatAt = -Infinity;
    }
    state.lastAt = Number.isFinite(now) ? now : state.lastAt;
  }

  function setAudio(state, active) {
    state.audioActive = active !== false;
  }

  function setStrengths(state, idle, music, now, immediate) {
    if (!state) return;
    var nextIdle = strengthFrom(idle, state.idleStrengthTarget);
    var nextMusic = strengthFrom(music, state.musicStrengthTarget);
    if (state.idleStrengthTarget === nextIdle && state.musicStrengthTarget === nextMusic && !immediate) return;
    var t = Number.isFinite(now) ? now : state.lastAt;
    state.idleStrengthFrom = immediate ? nextIdle : state.idleStrength;
    state.musicStrengthFrom = immediate ? nextMusic : state.musicStrength;
    state.idleStrengthTarget = nextIdle;
    state.musicStrengthTarget = nextMusic;
    state.strengthsAt = t;
    if (immediate) {
      state.idleStrength = nextIdle;
      state.musicStrength = nextMusic;
    }
  }

  function updateStrengths(state, t) {
    var u = clamp((t - state.strengthsAt) / 200, 0, 1);
    var k = smoothstep(u);
    state.idleStrength = state.idleStrengthFrom + (state.idleStrengthTarget - state.idleStrengthFrom) * k;
    state.musicStrength = state.musicStrengthFrom + (state.musicStrengthTarget - state.musicStrengthFrom) * k;
    if (u === 1) {
      state.idleStrength = state.idleStrengthTarget;
      state.musicStrength = state.musicStrengthTarget;
    }
  }

  function beat(state, msg, now) {
    if (!state || state.mode !== 'music' || !msg) return;
    var t = Number.isFinite(now) ? now : 0;
    var bpm = Number(msg.bpm);
    if (Number.isFinite(bpm)) state.bpm = clamp(bpm, 60, 200);
    state.conf = clamp(Number(msg.conf) || 0, 0, 1);
    state.phase = ((Number(msg.phase) || 0) % 4 + 4) % 4;
    if (state.phase === 0) state.tiltDir = state.beatCount % 2 === 0 ? 1 : -1;
    state.beatCount += 1;
    state.lastBeatAt = t;
    state.lastAt = t;
  }

  function idleDy(t) {
    // 5.9 s, 4.3 s and 6.7 s: no obvious short repeating pattern.
    return 0.275 * Math.sin(TAU * t / 5900 + 0.4) +
      0.15 * Math.sin(TAU * t / 4300 + 2.1) +
      0.075 * Math.sin(TAU * t / 6700 + 4.4);
  }

  function idleTheta(t) {
    return 0.2375 * Math.sin(TAU * t / 6100 + 1.7) +
      0.1625 * Math.sin(TAU * t / 3700 + 3.5) +
      0.0875 * Math.sin(TAU * t / 5200 + 0.2);
  }

  function smoothstep(v) {
    return v * v * (3 - 2 * v);
  }

  function update(state, now, head) {
    if (!state) return { dy: 0, theta: 0 };
    var t = Number.isFinite(now) ? now : 0;
    var previous = state.lastAt || t - 16;
    var dt = clamp((t - previous) / 1000, 0, 0.1);
    state.lastAt = t;
    var nod = Math.max(0, Number(head && head.nodPx) || 0);
    var tilt = Math.max(0, Number(head && head.tiltDeg) || 0) * Math.PI / 180;
    updateStrengths(state, t);
    var idleStrength = state.idleStrength;
    var musicStrength = state.musicStrength;
    var targetDy = 0;
    var targetTheta = 0;
    var tau = 0.14;

    if (state.mode === 'off') {
      tau = 0.09;
    } else if (state.mode === 'idle') {
      targetDy = idleDy(t) * nod * idleStrength;
      targetTheta = idleTheta(t) * tilt * idleStrength;
      tau = 0.12;
    } else {
      var fresh = state.audioActive && t - state.lastBeatAt <= 2000;
      if (fresh) {
        var interval = 60000 / state.bpm;
        var elapsed = Math.max(0, t - state.lastBeatAt);
        var attack = 70;
        var hold = 25; // keep the downbeat readable even at 30 fps
        var release = Math.max(100, interval * 0.6);
        var releaseU = 0;
        var pulse;
        if (elapsed < attack) {
          pulse = smoothstep(elapsed / attack);
          tau = 0.004;
        } else if (elapsed < attack + hold) {
          pulse = 1;
          tau = 0.025;
        } else {
          releaseU = clamp((elapsed - attack - hold) / (release - hold), 0, 1);
          pulse = Math.pow(1 - releaseU, 3); // ease-out return to the neck position
          tau = 0.025;
        }
        // Above 130%, the return includes a small upward hop (~15% of the
        // pulse), then lands exactly at zero. Below that, keep the calm nod.
        if (musicStrength >= 1.3 && elapsed >= attack + hold) {
          if (releaseU > 0.55) {
            var bounceU = (releaseU - 0.55) / 0.45;
            var hop = 0.15 * clamp((musicStrength - 1.3) / 0.3, 0, 1);
            pulse -= hop * Math.sin(Math.PI * bounceU);
          }
        }
        var strong = state.phase === 0;
        var effectiveConf = confEff(state.conf, musicStrength);
        targetDy = nod * musicStrength * effectiveConf * (strong ? 1 : 0.78) * pulse;
        targetTheta = tilt * musicStrength * effectiveConf * state.tiltDir * (strong ? 0.85 : 0.3) * pulse;
      } else {
        // Silence/lost beats returns to breathing rather than freezing mid-nod.
        targetDy = idleDy(t) * nod * idleStrength;
        targetTheta = idleTheta(t) * tilt * idleStrength;
        tau = 0.22;
      }
    }

    var k = dt > 0 ? 1 - Math.exp(-dt / tau) : 0;
    state.pose.dy += (targetDy - state.pose.dy) * k;
    state.pose.theta += (targetTheta - state.pose.theta) * k;
    state.pose.dy = clamp(state.pose.dy, -3 * nod, 3 * nod);
    state.pose.theta = clamp(state.pose.theta, -2 * tilt, 2 * tilt);
    return state.pose;
  }

  return {
    parseHeadPin: parseHeadPin,
    parseStrengthPin: parseStrengthPin,
    modeFrom: modeFrom,
    strengthFrom: strengthFrom,
    confEff: confEff,
    createState: createState,
    setMode: setMode,
    setAudio: setAudio,
    setStrengths: setStrengths,
    beat: beat,
    update: update,
  };
});
