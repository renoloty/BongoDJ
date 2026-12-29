'use strict';

/**
 * BongoDJ overlay renderer — HTML + Canvas 2D, no framework, no build step.
 *
 * Served at /overlay (index.html).  Everything is loaded from absolute URLs
 * because relative paths would resolve against /overlay instead of the
 * project root.
 *
 * Data: EventSource on /events (or ?src=<url>).  The skin is loaded from
 * /skins/<skin>/skin.json (WP12: child skins merge over default).  Draw order:
 * deck_base -> moving parts -> face -> paws (or skin.layers when present).
 *
 * URL parameters:
 *   ?skin=<id>      pin a skin for this source (wins over helper settings.skin)
 *   ?src=<url>      alternate SSE endpoint
 *   ?debug=1        connection/FPS/pose overlay + red control hitboxes
 *   ?bg=%23rrggbb   preview background (default: transparent)
 *   ?white=0|1|card|sticker  pin white background for this source (ignore helper)
 *   ?idleStrength=0..3 / ?musicStrength=0..3  pin bob strength for this source
 */

(function () {
  /* ------------------------------------------------------------------ */
  /* parameters + constants                                              */
  /* ------------------------------------------------------------------ */

  var params = new URLSearchParams(window.location.search);
  var SKIN_PIN = BongoAssets.parseSkinPin(params.get('skin'));
  var DEBUG = params.get('debug') === '1';
  var SRC = params.get('src') || null;
  var BG = normalizeColor(params.get('bg'));
  var WHITE_PIN = BongoBgWhite.parseWhitePin(params.get('white'));
  var HEAD_PIN = BongoBob.parseHeadPin(params.get('head'));
  var IDLE_STRENGTH_PIN = BongoBob.parseStrengthPin(params.get('idleStrength'));
  var MUSIC_STRENGTH_PIN = BongoBob.parseStrengthPin(params.get('musicStrength'));

  var ANGLE_PER_TICK = 0.06; // rad per jog rel tick (PLAN §4 / WP2)
  var KNOB_RANGE_DEG = 270; // (v - 0.5) * 270 degrees
  var FACE_BLINK_MS = 120;
  var BLINK_MIN_MS = 2500;
  var BLINK_MAX_MS = 6000;
  var VIBE_WINDOW_MS = 30000;
  var VIBE_IDLE_MS = 3000;
  var FX_HYPE_MS = 1500;
  var FPS_SAMPLE_MS = 500;
  var MAX_OMEGA = 60; // rad/s, keeps a weird event burst from spinning forever

  /* ------------------------------------------------------------------ */
  /* runtime state                                                       */
  /* ------------------------------------------------------------------ */

  var canvas = null;
  var ctx = null;
  var VIEW = { w: 1600, h: 900 };
  var skin = null;
  var skinName = 'default'; // skin currently drawn (WP12 state.skinName)
  var skinReady = false;
  var skinLoadToken = 0;
  var loadingSkinName = null;
  var images = Object.create(null); // name -> HTMLImageElement
  var missing = [];
  var paws = null;
  var values = null;
  var jogSpin = null;
  var helperBgWhite = false;
  var helperBgStyle = 'sticker';
  var whiteResolved = BongoBgWhite.resolveWhite(WHITE_PIN, { bgWhite: helperBgWhite, bgStyle: helperBgStyle });
  var bgWhite = whiteResolved.on;
  var bgStyle = whiteResolved.style;
  var helperHeadMode = 'idle';
  var helperIdleStrength = 1;
  var helperMusicStrength = 1;
  var helperSkin = 'default';
  var bobState = BongoBob.createState(HEAD_PIN || helperHeadMode);
  BongoBob.setStrengths(
    bobState,
    IDLE_STRENGTH_PIN === null ? helperIdleStrength : IDLE_STRENGTH_PIN,
    MUSIC_STRENGTH_PIN === null ? helperMusicStrength : MUSIC_STRENGTH_PIN,
    0,
    true
  );
  var bobPose = { dy: 0, theta: 0 };
  var buttonGlow = Object.create(null);
  var lastPawRender = { L: null, R: null };

  var lastFrameTs = 0;
  var lastFaceName = 'face_idle';
  var fps = 0;
  var fpsStart = 0;
  var fpsFrames = 0;

  var face = {
    blinkUntil: 0,
    nextBlinkAt: Infinity,
    lastPlayAt: { '1': -Infinity, '2': -Infinity },
    hypeUntil: 0,
  };
  var lastActivity = -Infinity;
  var lastEvent = null;

  var conn = 'connecting';
  var device = null;
  var es = null;
  var reconnectTimer = 0;
  var everConnected = false;
  var finished = false;

  /* ------------------------------------------------------------------ */
  /* small helpers                                                       */
  /* ------------------------------------------------------------------ */

  function clamp01(v) {
    if (!Number.isFinite(v)) return 0;
    if (v < 0) return 0;
    if (v > 1) return 1;
    return v;
  }

  function lerp(a, b, t) {
    return a + (b - a) * t;
  }

  function rand(min, max) {
    return min + Math.random() * (max - min);
  }

  function round3(v) {
    return Math.round(v * 1000) / 1000;
  }

  function normalizeColor(value) {
    if (!value) return null;
    var v = String(value).trim();
    if (!/^#?[0-9a-fA-F]{3,8}$/.test(v)) return null;
    return v.charAt(0) === '#' ? v : '#' + v;
  }

  function applyBackground(color) {
    if (!color) return;
    document.documentElement.style.background = color;
    document.body.style.background = color;
  }

  function fatal(err) {
    finished = true;
    conn = 'error';
    var message = 'BongoDJ overlay failed: ' + (err && err.message ? err.message : String(err));
    if (window.console) console.error(message);
    var node = document.getElementById('fatal');
    if (node) {
      node.hidden = false;
      node.textContent = message;
    }
  }

  /* ------------------------------------------------------------------ */
  /* skin + asset loading                                                */
  /* ------------------------------------------------------------------ */

  function normalizeSkin(json) {
    var out = json && typeof json === 'object' ? json : {};
    if (Array.isArray(out.canvas) && out.canvas.length === 2) {
      out.canvas = [Number(out.canvas[0]) || 1600, Number(out.canvas[1]) || 900];
    } else {
      out.canvas = [1600, 900];
    }
    out.jogs = out.jogs || {};
    out.knobs = out.knobs || {};
    out.faders = out.faders || {};
    out.paws = out.paws || {};
    out.deckOnScreen = out.deckOnScreen || { 1: 'R', 2: 'L' };
    out.channelOnScreen = out.channelOnScreen || out.deckOnScreen;
    out.layers = Array.isArray(out.layers) && out.layers.length
      ? out.layers
      : ['deck_base', '@moving', '@face', '@paws'];
    return out;
  }

  function fetchJson(url) {
    return fetch(url, { cache: 'no-store' }).then(function (res) {
      if (!res.ok) throw new Error('GET ' + url + ' -> ' + res.status);
      return res.json();
    });
  }

  function loadImageInto(entry, target) {
    return new Promise(function (resolve) {
      var img = new Image();
      img.onload = function () {
        target[entry.name] = img;
        resolve(true);
      };
      img.onerror = function () {
        resolve(false);
      };
      img.src = entry.url;
    });
  }

  /**
   * Fetch + merge a skin and load every resolved image into fresh maps.
   * Nothing global changes until the returned bundle is applied, so a skin
   * switch is all-or-nothing and never mixes two skins on screen.
   */
  function loadSkinBundle(name, allowMissing) {
    return fetchJson(BongoAssets.skinJsonUrl(name)).then(function (raw) {
      var needsBase = !!(raw && raw.extends === 'default' && name !== 'default');
      var basePromise = needsBase
        ? fetchJson(BongoAssets.skinJsonUrl('default'))
        : Promise.resolve(null);
      return basePromise.then(function (base) {
        var merged = normalizeSkin(BongoAssets.mergeSkin(raw, base));
        var entries = BongoAssets.list(name, raw);
        var map = Object.create(null);
        var miss = [];
        return Promise.all(
          entries.map(function (entry) {
            return loadImageInto(entry, map).then(function (ok) {
              if (!ok) miss.push(entry.name);
            });
          })
        ).then(function () {
          var required = miss.filter(function (asset) {
            return !BongoAssets.isOptionalAsset(asset);
          });
          if (required.length && !allowMissing) {
            throw new Error('missing skin images for ' + name + ': ' + required.join(', '));
          }
          return { name: name, raw: raw, json: merged, images: map, missing: miss };
        });
      });
    });
  }

  function applySkinBundle(bundle, initial) {
    skin = bundle.json;
    images = bundle.images;
    missing = bundle.missing.slice();
    skinName = bundle.name;
    planeCache = null;
    lastPawRender = { L: null, R: null };
    VIEW.w = skin.canvas[0];
    VIEW.h = skin.canvas[1];
    if (canvas) {
      if (canvas.width !== VIEW.w) canvas.width = VIEW.w;
      if (canvas.height !== VIEW.h) canvas.height = VIEW.h;
      if (skin.pixelated) {
        ctx.imageSmoothingEnabled = false;
        canvas.style.imageRendering = 'pixelated';
      } else {
        ctx.imageSmoothingEnabled = true;
        canvas.style.imageRendering = '';
      }
    }
    if (initial) {
      paws = BongoPaw.createState({
        deckOnScreen: skin.deckOnScreen,
        channelOnScreen: skin.channelOnScreen,
      });
      initValues();
      face.nextBlinkAt = performance.now() + rand(BLINK_MIN_MS, BLINK_MAX_MS);
    } else if (paws) {
      // Keep paw records (held buttons, poses) but follow the new skin's sides.
      paws.opts.deckOnScreen = skin.deckOnScreen;
      paws.opts.channelOnScreen = skin.channelOnScreen;
    }
    if (missing.length && window.console) {
      console.warn('[overlay] missing skin images: ' + missing.join(', '));
    }
    resize();
  }

  /** Switch skins live.  Rapid requests: only the last one may apply. */
  function requestSkin(name) {
    if (!skinReady) return;
    if (name === skinName) {
      if (loadingSkinName) {
        skinLoadToken += 1; // cancel the in-flight load; we are already on the target
        loadingSkinName = null;
      }
      return;
    }
    if (name === loadingSkinName) return;
    var token = ++skinLoadToken;
    loadingSkinName = name;
    loadSkinBundle(name, false)
      .then(function (bundle) {
        if (token !== skinLoadToken) return;
        loadingSkinName = null;
        applySkinBundle(bundle, false);
      })
      .catch(function (err) {
        if (token !== skinLoadToken) return;
        loadingSkinName = null;
        if (window.console) {
          console.warn(
            '[overlay] could not load skin "' + name + '": ' +
              (err && err.message ? err.message : String(err))
          );
        }
      });
  }

  function mkValue(v) {
    return { cur: v, tgt: v };
  }

  function initValues() {
    values = {
      knob: {
        L: { hi: mkValue(0.5), mid: mkValue(0.5), low: mkValue(0.5), filter: mkValue(0.5) },
        R: { hi: mkValue(0.5), mid: mkValue(0.5), low: mkValue(0.5), filter: mkValue(0.5) },
      },
      fader: {
        L: { vol: mkValue(1) },
        R: { vol: mkValue(1) },
        x: { xfader: mkValue(0.5) },
      },
    };
    jogSpin = {
      L: { angle: 0, omega: 0, lastAt: -1 },
      R: { angle: 0, omega: 0, lastAt: -1 },
    };
  }

  function deckSide(deck) {
    var map = skin && skin.deckOnScreen ? skin.deckOnScreen : { 1: 'R', 2: 'L' };
    var side = map[deck];
    if (side === 'L' || side === 'R') return side;
    return deck === '2' ? 'L' : 'R';
  }

  function channelSide(deck) {
    var map = skin && skin.channelOnScreen ? skin.channelOnScreen : { 1: 'R', 2: 'L' };
    var side = map[deck];
    if (side === 'L' || side === 'R') return side;
    return deck === '2' ? 'L' : 'R';
  }

  /* ------------------------------------------------------------------ */
  /* control values                                                      */
  /* ------------------------------------------------------------------ */

  function routeValue(id, raw, instant) {
    var v = clamp01(Number(raw));
    var m;

    m = /^(?:eq_(hi|mid|low)|(filter))_([12])$/.exec(id);
    if (m) {
      var band = values.knob[channelSide(m[3])][m[1] || m[2]];
      band.tgt = v;
      if (instant) band.cur = v;
      return;
    }

    m = /^vol_([12])$/.exec(id);
    if (m) {
      var fader = values.fader[channelSide(m[1])].vol;
      fader.tgt = v;
      if (instant) fader.cur = v;
      return;
    }

    if (id === 'xfader') {
      var x = values.fader.x.xfader;
      x.tgt = v;
      if (instant) x.cur = v;
    }
    // filter is handled with the EQ knobs above.
  }

  function rotateJog(id, v, now) {
    var m = /^jog_([12])$/.exec(id);
    if (!m) return;
    var j = jogSpin[deckSide(m[1])];
    var delta = v * ANGLE_PER_TICK;
    j.angle += delta;
    if (Math.abs(j.angle) > 1e6) j.angle %= Math.PI * 2;

    var dt = Math.max(8, now - (j.lastAt > 0 ? j.lastAt : now - 16));
    var inst = delta / (dt / 1000);
    if (inst > MAX_OMEGA) inst = MAX_OMEGA;
    if (inst < -MAX_OMEGA) inst = -MAX_OMEGA;
    j.omega = j.omega * 0.6 + inst * 0.4;
    j.lastAt = now;
  }

  /* ------------------------------------------------------------------ */
  /* SSE                                                                 */
  /* ------------------------------------------------------------------ */

  function setHelperSettings(value, style, headMode, idleStrength, musicStrength, skinId) {
    if (value !== undefined) helperBgWhite = BongoBgWhite.fromBool(value);
    if (style !== undefined) helperBgStyle = BongoBgWhite.styleFrom(style);
    if (headMode !== undefined) helperHeadMode = BongoBob.modeFrom(headMode);
    if (idleStrength !== undefined) helperIdleStrength = BongoBob.strengthFrom(idleStrength, helperIdleStrength);
    if (musicStrength !== undefined) helperMusicStrength = BongoBob.strengthFrom(musicStrength, helperMusicStrength);
    if (skinId !== undefined) {
      helperSkin = BongoAssets.skinFrom(skinId);
      requestSkin(BongoAssets.resolveSkin(SKIN_PIN, helperSkin));
    }
    BongoBob.setStrengths(
      bobState,
      IDLE_STRENGTH_PIN === null ? helperIdleStrength : IDLE_STRENGTH_PIN,
      MUSIC_STRENGTH_PIN === null ? helperMusicStrength : MUSIC_STRENGTH_PIN,
      performance.now()
    );
    var resolved = BongoBgWhite.resolveWhite(WHITE_PIN, { bgWhite: helperBgWhite, bgStyle: helperBgStyle });
    bgWhite = resolved.on;
    bgStyle = resolved.style;
  }

  function handleSnapshot(msg, now) {
    var controls = msg.controls && typeof msg.controls === 'object' ? msg.controls : {};
    buttonGlow = Object.create(null);
    Object.keys(controls).forEach(function (id) {
      var v = Number(controls[id]);
      if (!Number.isFinite(v)) return;
      routeValue(id, v, true);
      BongoPaw.setGlow(buttonGlow, id, v, now);
      if (/^play_[12]$/.test(id) && v >= 0.5) face.lastPlayAt[id.slice(5)] = now;
    });
    if (msg.settings && typeof msg.settings === 'object') {
      setHelperSettings(msg.settings.bgWhite, msg.settings.bgStyle, msg.settings.headMode, msg.settings.idleStrength, msg.settings.musicStrength, msg.settings.skin);
    }
    if (msg.audio && typeof msg.audio === 'object') BongoBob.setAudio(bobState, msg.audio.active !== false);
  }

  function handleEvent(ev, now) {
    var id = ev.id;
    var kind = ev.kind;
    var v = Number(ev.v);
    if (typeof id !== 'string' || !Number.isFinite(v)) return;

    lastEvent = { id: id, kind: kind, v: v, at: now };
    lastActivity = now;

    if (kind === 'abs') routeValue(id, v, false);
    if (/^jog_[12]$/.test(id)) rotateJog(id, v, now);
    // fx_on no longer triggers hype (simplified mapping: hype only while scratching)
    if (kind === 'btn' && /^play_[12]$/.test(id) && v >= 0.5) {
      face.lastPlayAt[id.slice(5)] = now;
    }
    if (kind === 'btn') BongoPaw.setGlow(buttonGlow, id, v, now);

    if (paws) BongoPaw.apply(paws, ev, now);
  }

  function handleMessage(msg) {
    if (!msg || typeof msg.type !== 'string') return;
    var now = performance.now();
    if (msg.type === 'snapshot') {
      handleSnapshot(msg, now);
    } else if (msg.type === 'ev') {
      handleEvent(msg, now);
    } else if (msg.type === 'device') {
      device = { connected: !!msg.connected, name: msg.name || 'device' };
    } else if (msg.type === 'settings') {
      setHelperSettings(msg.bgWhite, msg.bgStyle, msg.headMode, msg.idleStrength, msg.musicStrength, msg.skin);
    } else if (msg.type === 'beat') {
      BongoBob.setMode(bobState, HEAD_PIN || helperHeadMode, now);
      BongoBob.beat(bobState, msg, now);
    } else if (msg.type === 'audio') {
      BongoBob.setAudio(bobState, msg.active !== false);
    }
  }

  function scheduleReconnect() {
    if (reconnectTimer) return;
    reconnectTimer = setTimeout(function () {
      reconnectTimer = 0;
      connect();
    }, 1500);
  }

  function connect() {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = 0;
    }
    if (es) {
      try {
        es.close();
      } catch (err) {
        /* ignore */
      }
      es = null;
    }
    conn = 'connecting';

    var source;
    try {
      source = new EventSource(SRC || '/events');
    } catch (err) {
      conn = 'error';
      scheduleReconnect();
      return;
    }
    es = source;

    source.onopen = function () {
      if (es !== source) return;
      conn = 'connected';
      if (everConnected && paws) BongoPaw.reset(paws);
      everConnected = true;
    };

    source.onerror = function () {
      if (es !== source) return;
      var closed = source.readyState === 2; // EventSource.CLOSED
      conn = closed ? 'closed' : 'reconnecting';
      if (closed) scheduleReconnect();
    };

    source.onmessage = function (e) {
      if (es !== source) return;
      var msg;
      try {
        msg = JSON.parse(e.data);
      } catch (err) {
        return;
      }
      try {
        handleMessage(msg);
      } catch (err) {
        if (window.console) console.error('[overlay] event handler failed', err);
      }
    };
  }

  /* ------------------------------------------------------------------ */
  /* per-frame interpolation                                             */
  /* ------------------------------------------------------------------ */

  function updateValues(dt, ts) {
    var k = 1 - Math.exp(-dt / 0.055); // ~55 ms ease
    ['L', 'R'].forEach(function (side) {
      ['filter', 'hi', 'mid', 'low'].forEach(function (band) {
        var v = values.knob[side][band];
        v.cur += (v.tgt - v.cur) * k;
      });
    });
    ['L', 'R'].forEach(function (side) {
      var v = values.fader[side].vol;
      v.cur += (v.tgt - v.cur) * k;
    });
    var xf = values.fader.x.xfader;
    xf.cur += (xf.tgt - xf.cur) * k;

    ['L', 'R'].forEach(function (side) {
      var j = jogSpin[side];
      if (j.lastAt > 0 && ts - j.lastAt > 70 && Math.abs(j.omega) > 0.002) {
        // Light flywheel after the last jog delta.  The exact finger movement
        // is already in j.angle; this only adds a short, decaying tail.
        j.angle += j.omega * dt * 0.22;
        j.omega *= Math.exp(-dt / 0.18);
        if (Math.abs(j.omega) < 0.01) j.omega = 0;
      }
    });
  }

  function updateBob(ts) {
    var mode = HEAD_PIN || helperHeadMode;
    if (bobState.mode !== mode) BongoBob.setMode(bobState, mode, ts);
    bobPose = BongoBob.update(bobState, ts, skin && skin.head);
  }

  function updateFps(ts) {
    if (!fpsStart) {
      fpsStart = ts;
      fpsFrames = 0;
    }
    fpsFrames += 1;
    if (ts - fpsStart >= FPS_SAMPLE_MS) {
      fps = (fpsFrames * 1000) / (ts - fpsStart);
      fpsStart = ts;
      fpsFrames = 0;
    }
  }

  /* ------------------------------------------------------------------ */
  /* face                                                                */
  /* ------------------------------------------------------------------ */

  function currentFace(ts) {
    if (ts >= face.nextBlinkAt) {
      face.blinkUntil = ts + FACE_BLINK_MS;
      face.nextBlinkAt = ts + rand(BLINK_MIN_MS, BLINK_MAX_MS);
    }
    if (paws && BongoPaw.isScratching(paws, ts)) return 'face_hype';
    if (ts < face.hypeUntil) return 'face_hype';
    if (ts < face.blinkUntil) return 'face_blink';
    var playing =
      ts - face.lastPlayAt['1'] < VIBE_WINDOW_MS || ts - face.lastPlayAt['2'] < VIBE_WINDOW_MS;
    if (playing && ts - lastActivity > VIBE_IDLE_MS) return 'face_vibe';
    return 'face_idle';
  }

  /* ------------------------------------------------------------------ */
  /* drawing                                                             */
  /* ------------------------------------------------------------------ */

  function drawFullCanvas(img, dx, dy) {
    if (!img) return;
    ctx.drawImage(img, dx || 0, dy || 0);
  }

  function drawJog(side) {
    var spec = skin.jogs[side];
    var img = images.jog_platter;
    if (!spec || !img) return;
    var halfW = img.width / 2;
    var halfH = img.height / 2;
    var rot = ((Number(spec.rot) || 0) * Math.PI) / 180;
    var j = jogSpin[side];

    ctx.save();
    ctx.translate(spec.cx, spec.cy);
    ctx.rotate(rot);
    ctx.scale((Number(spec.rx) || 200) / halfW, (Number(spec.ry) || 200) / halfH);
    ctx.rotate(j.angle);
    ctx.drawImage(img, -halfW, -halfH);
    ctx.restore();
  }

  /*
   * Axes of the table plane on screen, so caps sit IN the controller's
   * perspective instead of being merely rotated:
   *   u = across the controller (crossfader slot direction)
   *   w = depth, pointing toward the viewer (channel fader slot direction)
   *   f = depth foreshortening (from the jog ellipses, ry/rx)
   */
  var planeCache = null;
  function unit(dx, dy) {
    var len = Math.sqrt(dx * dx + dy * dy) || 1;
    return { x: dx / len, y: dy / len };
  }
  function planeAxes() {
    if (planeCache) return planeCache;
    var u = { x: 1, y: 0 };
    var w = { x: 0, y: 1 };
    var fx = skin.faders && skin.faders.x;
    if (fx && fx.from && fx.to) u = unit(fx.to[0] - fx.from[0], fx.to[1] - fx.from[1]);
    var fl = skin.faders && (skin.faders.L || skin.faders.R);
    if (fl && fl.from && fl.to) w = unit(fl.from[0] - fl.to[0], fl.from[1] - fl.to[1]);
    // fader value direction must not flip the plane: u points screen-right,
    // w points toward the viewer (screen-down)
    if (u.x < 0) u = { x: -u.x, y: -u.y };
    if (w.y < 0) w = { x: -w.x, y: -w.y };
    var f = 0.45;
    var jl = skin.jogs && skin.jogs.L;
    var jr = skin.jogs && skin.jogs.R;
    if (jl && jr && jl.rx && jr.rx) f = (jl.ry / jl.rx + jr.ry / jr.rx) / 2;
    planeCache = { u: u, w: w, f: f };
    return planeCache;
  }
  // map image x -> u, image y -> w * depthScale, centred at (x, y)
  function setPlaneTransform(x, y, depthScale) {
    var p = planeAxes();
    ctx.transform(p.u.x, p.u.y, p.w.x * depthScale, p.w.y * depthScale, x, y);
  }

  function drawKnobs() {
    var img = images.knob_cap;
    if (!img) return;
    var halfW = img.width / 2;
    var halfH = img.height / 2;
    var p = planeAxes();

    ['L', 'R'].forEach(function (side) {
      var spec = skin.knobs[side];
      if (!spec) return;
      var r = Number(spec.rx) || halfW; // real (unforeshortened) knob radius
      ['filter', 'hi', 'mid', 'low'].forEach(function (band) {
        var pos = spec[band];
        if (!pos) return;
        var angle = ((values.knob[side][band].cur - 0.5) * KNOB_RANGE_DEG * Math.PI) / 180;
        ctx.save();
        setPlaneTransform(pos[0], pos[1], Math.max(p.f, 0.75));
        ctx.scale(r / halfW, r / halfH);
        ctx.rotate(angle);
        ctx.drawImage(img, -halfW, -halfH);
        ctx.restore();
      });
    });
  }

  function drawFader(key, capName, value) {
    var spec = skin.faders[key];
    var img = images[capName];
    if (!spec || !img || !spec.from || !spec.to) return;
    var t = clamp01(value);
    var x = lerp(spec.from[0], spec.to[0], t);
    var y = lerp(spec.from[1], spec.to[1], t);
    // cap image: x axis = across the controller, y axis = depth. Drawn in the
    // table plane so it shares the controller's perspective.
    ctx.save();
    setPlaneTransform(x, y, Math.max(planeAxes().f, 0.75));
    ctx.drawImage(img, -img.width / 2, -img.height / 2);
    ctx.restore();
  }

  function drawMoving() {
    drawJog('L');
    drawJog('R');
    drawKnobs();
    drawFader('L', 'fader_cap', values.fader.L.vol.cur);
    drawFader('R', 'fader_cap', values.fader.R.vol.cur);
    drawFader('x', 'xfader_cap', values.fader.x.xfader.cur);
  }

  function drawFace(ts) {
    var name = currentFace(ts);
    lastFaceName = name;
    var img = images[name];
    if (!img) img = images.face_idle;
    if (img) drawFullCanvas(img);
  }

  function traceHeadClip(clip) {
    if (!Array.isArray(clip) || clip.length < 3) return false;
    for (var i = 0; i < clip.length; i += 1) {
      var pt = clip[i];
      if (!Array.isArray(pt) || pt.length < 2) return false;
      if (!Number.isFinite(Number(pt[0])) || !Number.isFinite(Number(pt[1]))) return false;
    }
    ctx.beginPath();
    for (var j = 0; j < clip.length; j += 1) {
      var x = Number(clip[j][0]);
      var y = Number(clip[j][1]);
      if (j === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.closePath();
    ctx.clip();
    return true;
  }

  function drawHead(ts) {
    var canBob = !!(images.cat_body && skin.head && skin.head.pivot);
    ctx.save();
    // THE POLYGON IS FIXED: clip() runs before the head bob transform so the
    // mask stays put while cat_body/face nod underneath it.
    if (skin.head && skin.head.clip) traceHeadClip(skin.head.clip);
    if (canBob) {
      var pivot = skin.head.pivot;
      ctx.translate(Number(pivot[0]) || 0, (Number(pivot[1]) || 0) + bobPose.dy);
      ctx.rotate(bobPose.theta);
      ctx.translate(-(Number(pivot[0]) || 0), -(Number(pivot[1]) || 0));
    }
    drawFullCanvas(images.cat_body);
    drawFace(ts);
    ctx.restore();
  }

  function deckForSide(side) {
    // Resolve the deck through deckOnScreen, just like the paw mapping.
    return skin.deckOnScreen && skin.deckOnScreen['1'] === side ? '1' : '2';
  }

  function drawButtons(ts) {
    var img = images.btn_glow;
    if (img && skin.buttons) {
      ['L', 'R'].forEach(function (side) {
        var spec = skin.buttons[side];
        if (!spec) return;
        ['play', 'cue'].forEach(function (kind) {
          var pos = spec[kind];
          if (!pos) return;
          var item = buttonGlow[kind + '_' + deckForSide(side)];
          if (!BongoPaw.glowLive(item, ts)) return;
          ctx.drawImage(img, (Number(pos[0]) || 0) - img.width / 2, (Number(pos[1]) || 0) - img.height / 2);
        });
      });
    }

    // WP14: every held pad glows. Missing pad_glow/pads is tolerated.
    var padImg = images.pad_glow;
    var pads = skin.pads;
    if (!padImg || !pads || typeof pads !== 'object') return;
    ['L', 'R'].forEach(function (side) {
      var spec = pads[side];
      if (!spec || typeof spec !== 'object') return;
      var deck = deckForSide(side);
      for (var n = 1; n <= 8; n += 1) {
        var pos = spec[String(n)];
        if (!pos) continue;
        var item = buttonGlow['pad_' + deck + '_' + n];
        if (!BongoPaw.glowLive(item, ts)) continue;
        ctx.drawImage(padImg, (Number(pos[0]) || 0) - padImg.width / 2, (Number(pos[1]) || 0) - padImg.height / 2);
      }
    });
  }

  function resolvePaw(side, pose) {
    var chain = BongoPaw.assetChain(pose);

    for (var i = 0; i < chain.length; i += 1) {
      var img = images['paw_' + side + '_' + chain[i]];
      if (img) return { img: img, mirror: false };
    }

    if (skin.mirrorPaws) {
      var other = side === 'L' ? 'R' : 'L';
      for (var j = 0; j < chain.length; j += 1) {
        var mirrored = images['paw_' + other + '_' + chain[j]];
        if (mirrored) return { img: mirrored, mirror: true };
      }
    }
    return null;
  }

  function drawPaws(ts) {
    ['L', 'R'].forEach(function (side) {
      if (!paws) return;
      var p = BongoPaw.poseFor(paws, side, ts);
      var resolved = resolvePaw(side, p.pose);
      var heldFallback = false;
      if (!resolved && (p.pose === 'play' || p.pose === 'cue' || /^pad_[1-8]$/.test(p.pose))) {
        resolved = lastPawRender[side] || resolvePaw(side, 'up');
        heldFallback = true;
      }
      if (!resolved) return;

      var dx = heldFallback ? resolved.dx || 0 : 0;
      var dy = heldFallback ? resolved.dy || 0 : 0;
      var isKnob = !heldFallback && (p.pose === 'knob_a' || p.pose === 'knob_b');
      var dedicated = isKnob ? images['paw_' + side + '_knob_' + (p.offset || 'mid')] : null;
      if (dedicated) {
        // one pose per knob; knob_b = small wrist wiggle so turning reads
        resolved = { img: dedicated, mirror: false };
        if (p.pose === 'knob_b') {
          dx = 3;
          dy = -2;
        }
      } else if (isKnob && p.offset) {
        var ko = skin.paws[side] && skin.paws[side].knobOffset;
        var off = ko && ko[p.offset];
        if (off) {
          dx = Number(off[0]) || 0;
          dy = Number(off[1]) || 0;
        }
      }

      if (p.pose === 'up') dy += bobPose.dy;
      if (!heldFallback) {
        lastPawRender[side] = { img: resolved.img, mirror: resolved.mirror, dx: dx, dy: dy - (p.pose === 'up' ? bobPose.dy : 0) };
      }

      if (resolved.mirror) {
        ctx.save();
        ctx.translate(VIEW.w, 0);
        ctx.scale(-1, 1);
        ctx.drawImage(resolved.img, dx, dy);
        ctx.restore();
      } else {
        ctx.drawImage(resolved.img, dx, dy);
      }
    });
  }

  function drawLayer(name, ts) {
    if (name === '@moving') {
      drawMoving();
    } else if (name === '@face') {
      drawFace(ts);
    } else if (name === '@paws') {
      drawPaws(ts);
    } else if (name === '@head') {
      drawHead(ts);
    } else if (name === '@buttons') {
      drawButtons(ts);
    } else if (images[name]) {
      drawFullCanvas(images[name]);
    }
  }

  function drawWhiteBackground() {
    var img = images['bg_white_' + bgStyle];
    if (img) {
      drawFullCanvas(img);
      return;
    }
    ctx.save();
    ctx.fillStyle = '#FFFFFF';
    ctx.fillRect(0, 0, VIEW.w, VIEW.h);
    ctx.restore();
  }

  function draw(ts) {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = 1;
    ctx.clearRect(0, 0, VIEW.w, VIEW.h);

    // After clearRect (and the ?bg= preview colour applied to the page),
    // white background sits under every layer.
    if (bgWhite) drawWhiteBackground();

    var layers = skin.layers;
    for (var i = 0; i < layers.length; i += 1) drawLayer(layers[i], ts);

    if (DEBUG) drawDebug(ts);
  }

  /* ------------------------------------------------------------------ */
  /* debug overlay                                                       */
  /* ------------------------------------------------------------------ */

  function drawDebug(ts) {
    var pL = paws ? BongoPaw.poseFor(paws, 'L', ts) : { pose: '—', control: null, offset: null };
    var pR = paws ? BongoPaw.poseFor(paws, 'R', ts) : { pose: '—', control: null, offset: null };
    var lines = [
      'SSE ' + conn + (device ? '   device ' + (device.connected ? 'ok' : 'off') + ' ' + device.name : ''),
      'skin ' + skinName + (SKIN_PIN ? ' (pinned)' : ' (helper)'),
      'FPS ' + fps.toFixed(1) + '   ' + VIEW.w + 'x' + VIEW.h + '   images ' + Object.keys(images).length +
        (missing.length ? '   MISSING ' + missing.join(',') : '') +
        '   white=' + (bgWhite ? bgStyle : 'off'),
      'paw L ' + pL.pose + '   ' + (pL.control || '—') + (pL.offset ? '   offset ' + pL.offset : ''),
      'paw R ' + pR.pose + '   ' + (pR.control || '—') + (pR.offset ? '   offset ' + pR.offset : ''),
      'head ' + (HEAD_PIN || helperHeadMode) + '   dy=' + round3(bobPose.dy) + '   tilt=' + round3(bobPose.theta * 180 / Math.PI) + '°' +
        '   idle=' + round3(bobState.idleStrength) + ' music=' + round3(bobState.musicStrength),
      'last ' + (lastEvent
        ? lastEvent.id + ' ' + lastEvent.kind + ' v=' + round3(lastEvent.v) + '   ' +
          ((ts - lastEvent.at) / 1000).toFixed(2) + 's ago'
        : '—'),
    ];

    ctx.save();
    ctx.font = '16px ui-monospace, Consolas, "Courier New", monospace';
    ctx.textBaseline = 'top';
    var width = 0;
    for (var i = 0; i < lines.length; i += 1) {
      width = Math.max(width, ctx.measureText(lines[i]).width);
    }
    var pad = 12;
    var lineH = 20;
    ctx.fillStyle = 'rgba(8, 8, 12, 0.82)';
    ctx.strokeStyle = 'rgba(255, 60, 60, 0.9)';
    ctx.lineWidth = 2;
    ctx.fillRect(12, 12, width + pad * 2, lines.length * lineH + pad * 1.6);
    ctx.strokeRect(12, 12, width + pad * 2, lines.length * lineH + pad * 1.6);
    ctx.fillStyle = '#ffffff';
    for (var k = 0; k < lines.length; k += 1) {
      ctx.fillText(lines[k], 12 + pad, 12 + pad * 0.8 + k * lineH);
    }

    // Red hitboxes for jog / knob / fader coordinates.
    ctx.strokeStyle = '#ff2020';
    ctx.lineWidth = 2;
    ['L', 'R'].forEach(function (side) {
      var j = skin.jogs[side];
      if (!j) return;
      ctx.save();
      ctx.translate(j.cx, j.cy);
      ctx.rotate(((Number(j.rot) || 0) * Math.PI) / 180);
      ctx.beginPath();
      ctx.ellipse(0, 0, Number(j.rx) || 200, Number(j.ry) || 200, 0, 0, Math.PI * 2);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(-6, 0);
      ctx.lineTo(6, 0);
      ctx.moveTo(0, -6);
      ctx.lineTo(0, 6);
      ctx.stroke();
      ctx.restore();
    });
    ['L', 'R'].forEach(function (side) {
      var k = skin.knobs[side];
      if (!k) return;
      ['filter', 'hi', 'mid', 'low'].forEach(function (band) {
        var pos = k[band];
        if (!pos) return;
        ctx.beginPath();
        ctx.arc(pos[0], pos[1], 12, 0, Math.PI * 2);
        ctx.stroke();
      });
    });
    Object.keys(skin.faders).forEach(function (key) {
      var f = skin.faders[key];
      if (!f || !f.from || !f.to) return;
      var t = key === 'x' ? values.fader.x.xfader.cur : values.fader[key].vol.cur;
      var x = lerp(f.from[0], f.to[0], clamp01(t));
      var y = lerp(f.from[1], f.to[1], clamp01(t));
      ctx.beginPath();
      ctx.moveTo(f.from[0], f.from[1]);
      ctx.lineTo(f.to[0], f.to[1]);
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(x, y, 8, 0, Math.PI * 2);
      ctx.stroke();
    });
    ctx.restore();
  }

  /* ------------------------------------------------------------------ */
  /* size + loop                                                         */
  /* ------------------------------------------------------------------ */

  function resize() {
    if (!canvas) return;
    var vw = window.innerWidth || VIEW.w;
    var vh = window.innerHeight || VIEW.h;
    var scale = Math.min(vw / VIEW.w, vh / VIEW.h);
    if (!Number.isFinite(scale) || scale <= 0) scale = 1;
    canvas.style.width = VIEW.w * scale + 'px';
    canvas.style.height = VIEW.h * scale + 'px';
  }

  function frame(ts) {
    if (finished) return;
    var dt = lastFrameTs ? Math.min(0.1, (ts - lastFrameTs) / 1000) : 1 / 60;
    lastFrameTs = ts;

    updateValues(dt, ts);
    updateBob(ts);
    draw(ts);
    updateFps(ts);
    requestAnimationFrame(frame);
  }

  /* ------------------------------------------------------------------ */
  /* boot                                                                */
  /* ------------------------------------------------------------------ */

  function boot() {
    canvas = document.getElementById('stage');
    if (!canvas || !canvas.getContext) {
      fatal('canvas element missing');
      return;
    }
    ctx = canvas.getContext('2d');
    if (!ctx) {
      fatal('Canvas 2D is not supported');
      return;
    }
    if (BG) applyBackground(BG);
    if (!window.EventSource) {
      fatal('EventSource is not supported');
      return;
    }

    resize();
    window.addEventListener('resize', resize);

    resolveInitialSkin()
      .then(function (name) {
        // The default leg keeps the old tolerant preload (legacy skins may
        // omit optional WP9 art); a character skin must be complete.
        return loadSkinBundle(name, name === 'default')
          .then(function (bundle) {
            applySkinBundle(bundle, true);
          })
          .catch(function (err) {
            if (name === 'default') throw err;
            if (window.console) {
              console.warn(
                '[overlay] could not load skin "' + name + '", using default: ' +
                  (err && err.message ? err.message : String(err))
              );
            }
            return loadSkinBundle('default', true).then(function (bundle) {
              applySkinBundle(bundle, true);
            });
          });
      })
      .then(function () {
        skinReady = true;
        connect();
        requestAnimationFrame(frame);
      })
      .catch(function (err) {
        fatal(err);
      });
  }

  /**
   * Pick the first skin before drawing anything so the default cat never
   * flashes when the helper already selected a character.  With ?src= we
   * cannot know the source settings yet: start on default and follow the
   * snapshot that arrives over SSE.
   */
  function resolveInitialSkin() {
    if (SKIN_PIN) return Promise.resolve(SKIN_PIN);
    if (SRC) return Promise.resolve('default');
    return fetchJson('/api/settings')
      .then(function (json) {
        return BongoAssets.skinFrom(json && json.skin);
      })
      .catch(function () {
        return 'default';
      });
  }

  /* ------------------------------------------------------------------ */
  /* introspection hook (debug page + automated page checks)             */
  /* ------------------------------------------------------------------ */

  window.__bongo = {
    getState: function () {
      var t = performance.now();
      return {
        skinName: skinName,
        skinPinned: SKIN_PIN,
        canvas: [VIEW.w, VIEW.h],
        loaded: Object.keys(images).length,
        missing: missing.slice(),
        connection: conn,
        device: device,
        fps: fps,
        face: lastFaceName,
        bgWhite: bgWhite,
        bgStyle: bgStyle,
        whitePinned: WHITE_PIN,
        headMode: HEAD_PIN || helperHeadMode,
        headPinned: HEAD_PIN,
        idleStrength: IDLE_STRENGTH_PIN === null ? helperIdleStrength : IDLE_STRENGTH_PIN,
        musicStrength: MUSIC_STRENGTH_PIN === null ? helperMusicStrength : MUSIC_STRENGTH_PIN,
        idleStrengthPinned: IDLE_STRENGTH_PIN,
        musicStrengthPinned: MUSIC_STRENGTH_PIN,
        bob: {
          dy: bobPose.dy,
          theta: bobPose.theta,
          idleStrength: bobState.idleStrength,
          musicStrength: bobState.musicStrength,
        },
        lastEvent: lastEvent,
        lastActivity: lastActivity,
        poses: paws
          ? { L: BongoPaw.poseFor(paws, 'L', t), R: BongoPaw.poseFor(paws, 'R', t) }
          : null,
        values: values,
      };
    },
    previewStrengths: function (idle, music) {
      BongoBob.setStrengths(
        bobState,
        IDLE_STRENGTH_PIN === null ? BongoBob.strengthFrom(idle, bobState.idleStrengthTarget) : IDLE_STRENGTH_PIN,
        MUSIC_STRENGTH_PIN === null ? BongoBob.strengthFrom(music, bobState.musicStrengthTarget) : MUSIC_STRENGTH_PIN,
        performance.now()
      );
    },
    reconnect: function () {
      connect();
    },
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
