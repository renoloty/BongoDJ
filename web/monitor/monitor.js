'use strict';

/**
 * BongoDJ setup + monitor.
 *
 * Setup:
 *  - preview iframe (/overlay), local preview background switch (dark/light/checker)
 *  - white-background option cards -> /api/settings, kept in sync by snapshot + settings events
 *  - copy OBS URL, collapsible MIDI diagnostics (open/closed remembered in localStorage)
 *
 * Monitor (diagnostics):
 *  - consumes the same-origin SSE stream (/events) produced by the Rust helper or
 *    web/dev/replay.js and renders every control ID from CONTRACTS.md §2.
 */

const LOG_MAX = 200;
const STORAGE_KEYS = {
  diagOpen: 'bongodj.setup.diagOpen',
  previewBg: 'bongodj.setup.previewBg',
};

const { t } = BongoI18n;

function storageGet(key) {
  try {
    return window.localStorage.getItem(key);
  } catch (err) {
    return null;
  }
}

function storageSet(key, value) {
  try {
    window.localStorage.setItem(key, value);
  } catch (err) {
    /* localStorage may be unavailable; the page still works without persistence */
  }
}

/* ------------------------------------------------------------------ */
/* control spec (65 IDs)                                               */
/* ------------------------------------------------------------------ */

const SPEC = new Map();

function addSpec(id, kind, group) {
  SPEC.set(id, { id, kind, group });
}

function buildSpec() {
  for (const n of [1, 2]) {
    const group = `deck${n}`;
    const id = (suffix) => `${suffix}_${n}`;

    for (const key of ['play', 'cue', 'sync', 'shift', 'loop_in', 'loop_out', 'reloop', 'cue_hp']) {
      addSpec(id(key), 'btn', group);
    }
    addSpec(id('padmode'), 'btn', group);
    addSpec(id('jog_touch'), 'touch', group);
    addSpec(id('jog'), 'rel', group);
    addSpec(id('jog_edge'), 'rel', group);
    for (const key of ['tempo', 'trim', 'eq_hi', 'eq_mid', 'eq_low', 'filter', 'vol']) {
      addSpec(id(key), 'abs', group);
    }
    addSpec(id('load'), 'btn', group);
    for (let pad = 1; pad <= 8; pad += 1) {
      addSpec(`pad_${n}_${pad}`, 'btn', group);
    }
  }

  addSpec('xfader', 'abs', 'mixer');
  addSpec('hp_mix', 'abs', 'mixer');

  addSpec('fx_level', 'abs', 'fx');
  addSpec('fx_on', 'btn', 'fx');
  addSpec('fx_select', 'btn', 'fx');
  addSpec('fx_prev', 'btn', 'fx');
  addSpec('fx_next', 'btn', 'fx');
  addSpec('browse', 'rel', 'fx');
  addSpec('browse_push', 'btn', 'fx');
}

buildSpec();

/* ------------------------------------------------------------------ */
/* tiny DOM helpers                                                    */
/* ------------------------------------------------------------------ */

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function panelHead(title, badge) {
  const head = el('div', 'panel-head');
  head.appendChild(el('h2', '', title));
  if (badge) head.appendChild(el('span', 'badge', badge));
  return head;
}

function sectionTitle(title) {
  return el('div', 'section-title', title);
}

/* ------------------------------------------------------------------ */
/* row registry                                                        */
/* ------------------------------------------------------------------ */

const ui = new Map();
const dirty = new Set();

function makeRow(id, kindOverride) {
  const spec = SPEC.get(id);
  const kind = kindOverride || (spec && spec.kind) || 'btn';
  const isPad = /^pad_[12]_[1-8]$/.test(id);

  const row = el('div', `row ${kind}${isPad ? ' pad' : ''}`);
  row.dataset.id = id;
  row.title = id;

  if (kind === 'abs') row.appendChild(el('i', 'fill'));
  row.appendChild(el('span', 'led'));
  row.appendChild(el('span', 'name', id));
  row.appendChild(el('span', 'meta'));
  row.appendChild(el('span', 'val', '—'));

  const ref = {
    id,
    kind,
    row,
    fill: row.querySelector('.fill'),
    meta: row.querySelector('.meta'),
    val: row.querySelector('.val'),
    value: undefined,
    sum: 0,
    lastDelta: 0,
    mode: null,
    shift: false,
    seen: false,
    sig: undefined,
    flashTimer: null,
  };
  ui.set(id, ref);
  return row;
}

/* ------------------------------------------------------------------ */
/* panels                                                              */
/* ------------------------------------------------------------------ */

function deckSections(n) {
  const id = (suffix) => `${suffix}_${n}`;
  const pads = [];
  for (let pad = 1; pad <= 8; pad += 1) pads.push(`pad_${n}_${pad}`);
  return [
    {
      title: 'Transport',
      buttonGrid: true,
      ids: ['play', 'cue', 'sync', 'shift', 'loop_in', 'loop_out', 'reloop', 'cue_hp'].map(id),
    },
    { title: 'Jog', ids: ['jog_touch', 'jog', 'jog_edge'].map(id) },
    {
      title: 'Channel',
      ids: ['tempo', 'trim', 'eq_hi', 'eq_mid', 'eq_low', 'filter', 'vol'].map(id),
    },
    { title: 'Pad · Load', ids: [id('padmode'), ...pads, id('load')] },
  ];
}

function appendSectionRows(body, section) {
  if (!section.buttonGrid) {
    for (const id of section.ids) body.appendChild(makeRow(id));
    return;
  }

  let grid = null;
  for (const id of section.ids) {
    const spec = SPEC.get(id);
    const isButton = spec && (spec.kind === 'btn' || spec.kind === 'touch');
    if (!isButton) {
      grid = null;
      body.appendChild(makeRow(id));
      continue;
    }
    if (!grid) {
      grid = el('div', 'control-grid');
      body.appendChild(grid);
    }
    grid.appendChild(makeRow(id));
  }
}

function buildDeckPanel(n) {
  const panel = document.getElementById(`panel-deck${n}`);
  panel.appendChild(panelHead(`Deck ${n}`, `CH ${n}`));
  const body = el('div', 'panel-body');
  for (const section of deckSections(n)) {
    body.appendChild(sectionTitle(section.title));
    appendSectionRows(body, section);
  }
  panel.appendChild(body);
}

function buildSimplePanel(panelId, title, badge, sections) {
  const panel = document.getElementById(panelId);
  panel.appendChild(panelHead(title, badge));
  const body = el('div', 'panel-body');
  for (const section of sections) {
    body.appendChild(sectionTitle(section.title));
    appendSectionRows(body, section);
  }
  panel.appendChild(body);
}

buildDeckPanel(1);
buildDeckPanel(2);

buildSimplePanel('panel-mixer', 'Mixer', 'CH 1 · 2', [
  { title: 'Fader', ids: ['xfader', 'hp_mix'] },
]);

buildSimplePanel('panel-fx', 'FX · Browse', 'BEAT FX', [
  { title: 'Beat FX', buttonGrid: true, ids: ['fx_level', 'fx_on', 'fx_select', 'fx_prev', 'fx_next'] },
  { title: 'Browse', buttonGrid: true, ids: ['browse', 'browse_push'] },
]);

document.getElementById('fact-controls').textContent = String(SPEC.size);
if (SPEC.size !== 65) {
  console.warn(`[monitor] control spec has ${SPEC.size} IDs, expected 65`);
}

/* ------------------------------------------------------------------ */
/* unknown IDs (helper drift / mapping debug)                          */
/* ------------------------------------------------------------------ */

let unknownCount = 0;
const factUnknown = document.getElementById('fact-unknown');

function ensureUnknownRow(id, kind) {
  if (ui.has(id)) return ui.get(id);
  const panel = document.getElementById('panel-unknown');
  let body = panel.querySelector('.panel-body');
  if (!body) {
    panel.appendChild(panelHead(t('Unknown IDs'), '!'));
    body = el('div', 'panel-body');
    panel.appendChild(body);
  }
  panel.classList.remove('hidden');
  const row = makeRow(id, kind);
  body.appendChild(row);
  unknownCount += 1;
  factUnknown.textContent = String(unknownCount);
  return ui.get(id);
}

/* ------------------------------------------------------------------ */
/* applying events                                                     */
/* ------------------------------------------------------------------ */

function setDeckModeFromPad(padId, mode) {
  const match = /^pad_([12])_[1-8]$/.exec(padId);
  if (!match) return;
  const ref = ui.get(`padmode_${match[1]}`);
  if (!ref) return;
  ref.mode = mode;
  dirty.add(ref.id);
}

function applyControl(id, kind, rawValue, extra) {
  let ref = ui.get(id);
  if (!ref) ref = ensureUnknownRow(id, kind);
  if (!ref) return;

  const value = Number(rawValue);

  if (kind === 'rel') {
    if (!Number.isFinite(value)) return;
    ref.sum += value;
    ref.lastDelta = value;
  } else if (kind === 'abs') {
    ref.value = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
  } else {
    ref.value = value ? 1 : 0;
    if (/^pad_[12]_[1-8]$/.test(id) && extra) {
      if (typeof extra.mode === 'string') {
        ref.mode = extra.mode;
        setDeckModeFromPad(id, extra.mode);
      }
      if (typeof extra.shift === 'boolean') ref.shift = extra.shift;
    }
  }
  ref.seen = true;
  dirty.add(id);
}

function fmtSigned(value) {
  const rounded = Math.round(value * 10) / 10;
  if (rounded > 0) return `+${rounded}`;
  return String(rounded);
}

function flashRow(ref) {
  const row = ref.row;
  row.classList.remove('flash');
  void row.offsetWidth; // restart the animation
  row.classList.add('flash');
  clearTimeout(ref.flashTimer);
  ref.flashTimer = setTimeout(() => {
    row.classList.remove('flash');
  }, 240);
}

function flush() {
  for (const id of dirty) {
    const ref = ui.get(id);
    if (!ref) continue;

    let sig;

    if (ref.kind === 'abs') {
      const value = ref.value === undefined ? 0 : ref.value;
      ref.fill.style.width = `${(value * 100).toFixed(1)}%`;
      ref.fill.style.opacity = value > 0 ? '1' : '0';
      ref.val.textContent = `${Math.round(value * 100)}%`;
      ref.row.title = `${id} = ${value.toFixed(3)}`;
      sig = `a:${Math.round(value * 100)}`;
    } else if (ref.kind === 'rel') {
      ref.val.textContent = fmtSigned(ref.sum);
      ref.meta.textContent = fmtSigned(ref.lastDelta);
      ref.meta.className = 'meta';
      if (ref.lastDelta > 0) ref.meta.classList.add('up');
      else if (ref.lastDelta < 0) ref.meta.classList.add('down');
      sig = `r:${ref.sum.toFixed(1)}:${ref.lastDelta.toFixed(1)}`;
      ref.lastDelta = 0;
    } else {
      ref.row.classList.toggle('on', !!ref.value);
      ref.val.textContent = ref.value ? '1' : '0';

      if (/^pad_[12]_[1-8]$/.test(ref.id)) {
        ref.meta.textContent = ref.mode
          ? `${ref.mode}${ref.shift ? ' · shift' : ''}`
          : ref.shift
            ? 'shift'
            : '';
      } else if (id.startsWith('padmode_') && ref.mode) {
        ref.meta.textContent = ref.mode;
      }
      sig = `b:${ref.value ? 1 : 0}:${ref.meta.textContent}`;
    }

    if (ref.sig !== undefined && ref.sig !== sig) flashRow(ref);
    ref.sig = sig;
  }
  dirty.clear();
}

/* ------------------------------------------------------------------ */
/* log                                                                 */
/* ------------------------------------------------------------------ */

const logEl = document.getElementById('log');
const logCountEl = document.getElementById('log-count');
const pauseBtn = document.getElementById('pause-btn');
const clearBtn = document.getElementById('clear-btn');
const lastEventEl = document.getElementById('last-event');

let emptyEl = document.getElementById('log-empty');
let paused = false;
let dropped = 0;
let logRows = 0;

function updatePauseLabel() {
  if (paused) pauseBtn.textContent = dropped ? `${t('Resume')} · ${dropped}` : t('Resume');
  else pauseBtn.textContent = t('Pause');
  pauseBtn.classList.toggle('active', paused);
}

function beforeAppend() {
  if (paused) {
    dropped += 1;
    updatePauseLabel();
    return null;
  }
  if (emptyEl && emptyEl.parentNode) {
    emptyEl.remove();
    emptyEl = null;
  }
  return {
    nearBottom: logEl.scrollHeight - logEl.scrollTop - logEl.clientHeight < 40,
  };
}

function afterAppend(node, nearBottom) {
  logEl.appendChild(node);
  logRows += 1;
  while (logRows > LOG_MAX) {
    const first = logEl.firstElementChild;
    if (!first) break;
    first.remove();
    logRows -= 1;
  }
  if (nearBottom) logEl.scrollTop = logEl.scrollHeight;
  logCountEl.textContent = t('{n} / {max} lines', { n: logRows, max: LOG_MAX });
}

function fmtTime(t) {
  return Number.isFinite(t) ? t.toFixed(2) : '—';
}

function fmtValue(ev) {
  const value = Number(ev.v);
  if (ev.kind === 'abs') return Number.isFinite(value) ? value.toFixed(3) : String(ev.v);
  if (ev.kind === 'rel') return fmtSigned(Number.isFinite(value) ? value : 0);
  return ev.v ? '1' : '0';
}

function fmtExtra(ev) {
  if (/^pad_[12]_[1-8]$/.test(ev.id)) {
    const mode = typeof ev.mode === 'string' ? ev.mode : '—';
    return `${mode}${ev.shift ? ' · shift' : ''}`;
  }
  return '';
}

function fmtRaw(raw) {
  if (Array.isArray(raw)) {
    return raw
      .map((b) => Number(b).toString(16).toUpperCase().padStart(2, '0'))
      .join(' ');
  }
  if (typeof raw === 'string' && raw.trim()) return raw.trim().toUpperCase();
  return '—';
}

function appendLogRow(cells, rowClass) {
  const ctx = beforeAppend();
  if (!ctx) return;
  const row = el('div', `log-row ${rowClass || ''}`);
  for (const [cellClass, text] of cells) {
    row.appendChild(el('span', cellClass, text));
  }
  afterAppend(row, ctx.nearBottom);
}

function appendInfo(kind, message, tone) {
  const ctx = beforeAppend();
  if (!ctx) return;
  const row = el('div', `log-row info ${tone || ''}`);
  row.appendChild(el('span', 'c-kind', kind));
  row.appendChild(el('span', 'c-msg', message));
  afterAppend(row, ctx.nearBottom);
}

function logEvent(ev) {
  appendLogRow(
    [
      ['c-t', fmtTime(ev.t)],
      ['c-id', ev.id],
      ['c-kind', ev.kind],
      ['c-v', fmtValue(ev)],
      ['c-extra', fmtExtra(ev)],
      ['c-raw', fmtRaw(ev.raw)],
    ],
    `k-${ev.kind}`,
  );
}

pauseBtn.addEventListener('click', () => {
  paused = !paused;
  if (!paused && dropped > 0) {
    const count = dropped;
    dropped = 0;
    appendInfo('sse', t('resumed · skipped {n} events while paused', { n: count }), 'ok');
  }
  updatePauseLabel();
});

clearBtn.addEventListener('click', () => {
  logEl.textContent = '';
  logRows = 0;
  dropped = 0;
  emptyEl = el('div', 'log-empty', t('Log cleared, waiting for events…'));
  logEl.appendChild(emptyEl);
  logCountEl.textContent = t('{n} / {max} lines', { n: 0, max: LOG_MAX });
  updatePauseLabel();
});

/* ------------------------------------------------------------------ */
/* header status chips                                                 */
/* ------------------------------------------------------------------ */

const appChip = document.getElementById('app-chip');
const appValue = document.getElementById('app-value');
const deviceChip = document.getElementById('device-chip');
const deviceValue = document.getElementById('device-value');
const sseDetail = document.getElementById('sse-detail');
const factSnapshot = document.getElementById('fact-snapshot');
const factReconnects = document.getElementById('fact-reconnects');
const fpsEl = document.getElementById('fps');
const epsEl = document.getElementById('eps');
const totalEl = document.getElementById('total');
const uptimeEl = document.getElementById('uptime');

let deviceSeen = false;
let deviceKnownFromEvent = false;
let deviceInferred = false;
let totalEvents = 0;
let evSecond = 0;
let eps = 0;
let lastTick = performance.now();
const startedAt = performance.now();
let lastDataAt = 0;
let sseRetries = 0;

function setAppState(state) {
  appChip.classList.remove('chip--wait', 'chip--live', 'chip--lost');
  if (state === 'live') {
    appChip.classList.add('chip--live');
    appValue.textContent = 'Live';
  } else if (state === 'lost') {
    appChip.classList.add('chip--lost');
    appValue.textContent = t('Disconnected');
  } else {
    appChip.classList.add('chip--wait');
    appValue.textContent = t('Connecting…');
  }
}

let deviceShown = { connected: false, name: '' };

function showDeviceState(connected, name) {
  deviceShown = { connected, name };
  deviceChip.classList.toggle('chip--ok', connected);
  deviceValue.textContent = connected
    ? t('{name} connected', { name })
    : t('No deck connected');
}

function setDevice(msg) {
  deviceSeen = true;
  deviceKnownFromEvent = true;
  showDeviceState(!!msg.connected, msg.name || 'DDJ-FLX4');
}

/* Device events are edge-triggered (connect/disconnect). If this page opens after
   the app already connected, the first event may have been missed; live control
   traffic is a safe hint until an authoritative device event arrives. */
function noteControlTraffic() {
  if (deviceKnownFromEvent || deviceInferred) return;
  deviceInferred = true;
  deviceSeen = true;
  showDeviceState(true, 'DDJ-FLX4');
}

/* ------------------------------------------------------------------ */
/* settings — white background cards + OBS URL                         */
/* ------------------------------------------------------------------ */

let bgWhite = false;
let bgStyle = 'sticker';
let headMode = 'idle';
let audioDevice = '';
let skin = 'default';
let lang = 'en';
let idleStrength = 1;
let musicStrength = 1;
let settingsReq = 0;
let audioDevicesReq = 0;
let audioActive = false;
let audioLevel = 0;
let audioName = '';
let audioSilent = false;
let lastAudibleAt = 0;
let musicSince = 0;
let beatResetTimer = null;
let logoBeatResetTimer = null;

const bgOptions = Array.from(document.querySelectorAll('[data-bg-option]'));
const settingsError = document.getElementById('settings-error');
const headOptions = Array.from(document.querySelectorAll('[data-head-option]'));
const charOptions = Array.from(document.querySelectorAll('[data-char-option]'));
const musicSettings = document.getElementById('music-settings');
const strengthSettings = document.getElementById('strength-settings');
const idleStrengthControl = document.getElementById('idle-strength-control');
const musicStrengthControl = document.getElementById('music-strength-control');
const strengthInputs = {
  idleStrength: document.getElementById('idle-strength'),
  musicStrength: document.getElementById('music-strength'),
};
const strengthOutputs = {
  idleStrength: document.getElementById('idle-strength-value'),
  musicStrength: document.getElementById('music-strength-value'),
};
const overlayPreview = document.getElementById('overlay-frame');
const strengthQueued = Object.create(null);
const strengthSending = Object.create(null);
const strengthActive = { idleStrength: false, musicStrength: false };
let strengthTimer = null;
let strengthLastSent = 0;
let strengthInFlight = false;
const audioDeviceSelect = document.getElementById('audio-device');
const bpmBadge = document.getElementById('bpm-badge');
const bpmValue = document.getElementById('bpm-value');
const audioStateEl = document.getElementById('audio-state');
const audioLevelValue = document.getElementById('audio-level-value');
const audioLevelFill = document.getElementById('audio-level-fill');
const audioMeter = document.getElementById('audio-meter');
const audioHint = document.getElementById('audio-hint');
const inputSilenceWarning = document.getElementById('input-silence-warning');
const brandCat = document.getElementById('brand-cat');

function renderBgChoice() {
  const active = !bgWhite ? 'off' : bgStyle;
  for (const btn of bgOptions) {
    const on = btn.dataset.bgOption === active;
    btn.classList.toggle('is-selected', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  }
}

function setBgWhite(value) {
  bgWhite = !!value;
  renderBgChoice();
}

function setBgStyle(value) {
  bgStyle = value === 'card' ? 'card' : 'sticker';
  renderBgChoice();
}

function showSettingsError(message) {
  if (!settingsError) return;
  if (message) {
    settingsError.textContent = message;
    settingsError.hidden = false;
  } else {
    settingsError.textContent = '';
    settingsError.hidden = true;
  }
}

function renderCharChoice() {
  for (const btn of charOptions) {
    const on = btn.dataset.charOption === skin;
    btn.classList.toggle('is-selected', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  }
}

function renderHeadChoice() {
  for (const btn of headOptions) {
    const on = btn.dataset.headOption === headMode;
    btn.classList.toggle('is-selected', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  }
  if (musicSettings) musicSettings.hidden = headMode !== 'music';
  if (strengthSettings) strengthSettings.hidden = headMode === 'off';
  if (idleStrengthControl) idleStrengthControl.hidden = headMode === 'off';
  if (musicStrengthControl) musicStrengthControl.hidden = headMode !== 'music';
  document.body.classList.toggle('head-music', headMode === 'music');
}

function strengthValue(key) {
  return key === 'idleStrength' ? idleStrength : musicStrength;
}

function validStrength(value) {
  const number = Number(value);
  return Number.isFinite(number) && number >= 0 && number <= 3 ? number : null;
}

function renderStrength(key) {
  const input = strengthInputs[key];
  const output = strengthOutputs[key];
  const percent = Math.round(strengthValue(key) * 100);
  if (input) {
    input.value = String(percent);
    input.style.setProperty('--fill', `${percent / 3}%`);
    input.setAttribute('aria-valuetext', `${percent}%`);
  }
  if (output) output.textContent = `${percent}%`;
}

function renderStrengths() {
  renderStrength('idleStrength');
  renderStrength('musicStrength');
}

function previewStrengths() {
  try {
    const preview = overlayPreview && overlayPreview.contentWindow;
    if (preview && preview.__bongo && typeof preview.__bongo.previewStrengths === 'function') {
      preview.__bongo.previewStrengths(idleStrength, musicStrength);
    }
  } catch (err) {
    /* The helper's SSE event remains the fallback while the iframe reloads. */
  }
}

function hasLocalStrength(key) {
  return strengthActive[key] ||
    Object.prototype.hasOwnProperty.call(strengthQueued, key) ||
    Object.prototype.hasOwnProperty.call(strengthSending, key);
}

function setLocalStrength(key, percent) {
  const value = validStrength(Number(percent) / 100);
  if (value === null) return;
  if (key === 'idleStrength') idleStrength = value;
  else musicStrength = value;
  renderStrength(key);
  previewStrengths();
}

function scheduleStrengthSend(immediate) {
  if (strengthInFlight || !Object.keys(strengthQueued).length) return;
  if (strengthTimer !== null) {
    if (!immediate) return;
    clearTimeout(strengthTimer);
  }
  const delay = immediate ? 0 : Math.max(0, 100 - (performance.now() - strengthLastSent));
  strengthTimer = setTimeout(sendStrengths, delay);
}

async function sendStrengths() {
  strengthTimer = null;
  if (strengthInFlight) return;
  const batch = {};
  for (const key of ['idleStrength', 'musicStrength']) {
    if (!Object.prototype.hasOwnProperty.call(strengthQueued, key)) continue;
    batch[key] = strengthQueued[key];
    strengthSending[key] = true;
    delete strengthQueued[key];
  }
  if (!Object.keys(batch).length) return;
  strengthInFlight = true;
  strengthLastSent = performance.now();
  try {
    const res = await fetch(`/api/settings?${new URLSearchParams(batch).toString()}`, { cache: 'no-store' });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    await res.json();
    showSettingsError('');
  } catch (err) {
    showSettingsError(t('Could not save the bob strength, please try again.'));
    appendInfo(t('settings'), t('changing the bob strength failed: {error}', { error: err.message }), 'err');
  } finally {
    for (const key of Object.keys(batch)) delete strengthSending[key];
    strengthInFlight = false;
    scheduleStrengthSend(false);
  }
}

function queueStrength(key, immediate) {
  strengthQueued[key] = strengthValue(key);
  scheduleStrengthSend(immediate);
}

for (const [key, input] of Object.entries(strengthInputs)) {
  if (!input) continue;
  input.addEventListener('pointerdown', () => { strengthActive[key] = true; });
  input.addEventListener('pointerup', () => { strengthActive[key] = false; });
  input.addEventListener('pointercancel', () => { strengthActive[key] = false; });
  input.addEventListener('input', () => {
    setLocalStrength(key, Number(input.value));
    queueStrength(key, false);
  });
  input.addEventListener('change', () => {
    strengthActive[key] = false;
    setLocalStrength(key, Number(input.value));
    queueStrength(key, true);
  });
  input.addEventListener('dblclick', () => {
    setLocalStrength(key, 100);
    queueStrength(key, true);
  });
}

for (const button of document.querySelectorAll('[data-strength-reset]')) {
  button.addEventListener('click', () => {
    const key = button.dataset.strengthReset;
    if (!(key in strengthInputs)) return;
    setLocalStrength(key, 100);
    queueStrength(key, true);
  });
}

function renderAudio() {
  const percent = Math.round(Math.min(1, Math.max(0, audioLevel)) * 100);
  const isInput = audioDevice.startsWith('in:');
  if (audioStateEl) audioStateEl.textContent = audioActive ? (audioName || (isInput ? t('Capturing an input device') : t('Capturing loopback'))) : t('No audio captured yet');
  if (audioLevelValue) audioLevelValue.textContent = `${percent}%`;
  if (audioLevelFill) audioLevelFill.style.transform = `scaleX(${Math.min(1, Math.max(0, audioLevel))})`;
  if (audioMeter) audioMeter.setAttribute('aria-valuenow', String(percent));
  if (audioHint) {
    const silent = audioLevel < 0.005 && performance.now() - Math.max(lastAudibleAt, musicSince) > 2500;
    audioHint.hidden = headMode !== 'music' || isInput || (audioActive && !silent);
  }
  if (inputSilenceWarning) inputSilenceWarning.hidden = headMode !== 'music' || !audioSilent;
}

async function loadAudioDevices() {
  const req = ++audioDevicesReq;
  try {
    const res = await fetch('/api/audio/devices', { cache: 'no-store' });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const json = await res.json();
    if (req !== audioDevicesReq || !audioDeviceSelect) return;
    const devices = Array.isArray(json.devices) ? json.devices.filter((name) => typeof name === 'string') : [];
    const inputs = Array.isArray(json.inputs) ? json.inputs.filter((name) => typeof name === 'string') : [];
    audioDeviceSelect.textContent = '';
    audioDeviceSelect.appendChild(el('option', '', t('Automatic (DDJ-FLX4)')));
    audioDeviceSelect.firstElementChild.value = '';
    const outputGroup = el('optgroup', '', '');
    outputGroup.label = t('Audio being played (loopback)');
    for (const name of devices) {
      const option = el('option', '', name);
      option.value = name;
      outputGroup.appendChild(option);
    }
    audioDeviceSelect.appendChild(outputGroup);
    const inputGroup = el('optgroup', '', '');
    inputGroup.label = t('Input devices (microphone, virtual cable)');
    for (const name of inputs) {
      const option = el('option', '', name);
      option.value = `in:${name}`;
      inputGroup.appendChild(option);
    }
    audioDeviceSelect.appendChild(inputGroup);
    audioDeviceSelect.value = audioDevice;
    if (audioDeviceSelect.value !== audioDevice) {
      const option = el('option', '', audioDevice);
      option.value = audioDevice;
      audioDeviceSelect.appendChild(option);
      audioDeviceSelect.value = audioDevice;
    }
    if (typeof json.active === 'string') {
      audioName = json.active;
      renderAudio();
    }
  } catch (err) {
    console.warn('[monitor] cannot list audio devices', err);
  }
}

function requestSkin(name, button) {
  if (!BongoAssets.isValidSkinName(name)) return;
  const reqId = ++settingsReq;
  if (button) button.classList.add('is-pending');
  fetch(`/api/settings?skin=${encodeURIComponent(name)}`, { cache: 'no-store' })
    .then((res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return res.json();
    })
    .then((json) => {
      if (reqId !== settingsReq) return;
      applySettings(json);
      showSettingsError('');
    })
    .catch((err) => {
      if (reqId !== settingsReq) return;
      showSettingsError(t('Could not change the character, please try again.'));
      appendInfo(t('settings'), t('changing the character failed: {error}', { error: err.message }), 'err');
    })
    .finally(() => {
      if (button) button.classList.remove('is-pending');
    });
}

function requestHeadMode(mode, button) {
  const reqId = ++settingsReq;
  if (button) button.classList.add('is-pending');
  fetch(`/api/settings?headMode=${encodeURIComponent(mode)}`, { cache: 'no-store' })
    .then((res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return res.json();
    })
    .then((json) => {
      if (reqId !== settingsReq) return;
      applySettings(json);
      showSettingsError('');
    })
    .catch((err) => {
      if (reqId !== settingsReq) return;
      showSettingsError(t('Could not change the head bob, please try again.'));
      appendInfo(t('settings'), t('changing the head bob failed: {error}', { error: err.message }), 'err');
    })
    .finally(() => {
      if (button) button.classList.remove('is-pending');
    });
}

function applySettings(json) {
  if (!json || typeof json !== 'object') return;
  if (BongoI18n.LANGS.includes(json.lang)) applyLang(json.lang);
  const previousMode = headMode;
  const previousSkin = skin;
  if (json.bgWhite !== undefined) bgWhite = !!json.bgWhite;
  if (json.bgStyle !== undefined) bgStyle = json.bgStyle === 'card' ? 'card' : 'sticker';
  if (['off', 'idle', 'music'].includes(json.headMode)) headMode = json.headMode;
  if (typeof json.audioDevice === 'string') audioDevice = json.audioDevice;
  if (typeof json.skin === 'string') {
    const nextSkin = BongoAssets.parseSkinPin(json.skin);
    if (nextSkin) skin = nextSkin;
  }
  const nextIdleStrength = validStrength(json.idleStrength);
  const nextMusicStrength = validStrength(json.musicStrength);
  if (nextIdleStrength !== null && !hasLocalStrength('idleStrength')) idleStrength = nextIdleStrength;
  if (nextMusicStrength !== null && !hasLocalStrength('musicStrength')) musicStrength = nextMusicStrength;
  if (previousMode !== headMode && headMode === 'music') {
    musicSince = performance.now();
    bpmValue.textContent = '—';
    loadAudioDevices();
  }
  renderBgChoice();
  renderCharChoice();
  renderHeadChoice();
  renderStrengths();
  if (audioDeviceSelect && audioDeviceSelect.value !== audioDevice) audioDeviceSelect.value = audioDevice;
  renderAudio();
  if (previousSkin !== skin) {
    paintBgThumbnails().catch((err) => console.warn('[monitor] thumbnail rendering failed', err));
  }
}

/* language: shared with the app window through settings.lang */

const langOptions = Array.from(document.querySelectorAll('[data-lang-option]'));

function applyLang(next) {
  const changed = next !== lang;
  lang = next;
  for (const button of langOptions) {
    const active = button.dataset.langOption === lang;
    button.classList.toggle('is-active', active);
    button.setAttribute('aria-pressed', String(active));
  }
  if (!changed) return;
  BongoI18n.setLang(lang, document.body);
  updatePauseLabel();
  logCountEl.textContent = t('{n} / {max} lines', { n: logRows, max: LOG_MAX });
  if (deviceSeen) showDeviceState(deviceShown.connected, deviceShown.name);
}

for (const button of langOptions) {
  button.addEventListener('click', () => {
    fetch(`/api/settings?lang=${button.dataset.langOption}`, { cache: 'no-store' })
      .then((res) => (res.ok ? res.json() : Promise.reject(new Error(`HTTP ${res.status}`))))
      .then((json) => {
        showSettingsError('');
        applySettings(json);
      })
      .catch(() => showSettingsError(t('Could not save to the app, please try again.')));
  });
}
applyLang(lang);

function applyAudio(json) {
  if (!json || typeof json !== 'object') return;
  audioActive = json.active === true;
  audioName = typeof json.device === 'string' ? json.device : '';
  audioSilent = json.silent === true;
  if (Number.isFinite(Number(json.level))) audioLevel = Math.min(1, Math.max(0, Number(json.level)));
  if (audioLevel >= 0.005) lastAudibleAt = performance.now();
  if (Number.isFinite(Number(json.bpm)) && Number(json.bpm) > 0) bpmValue.textContent = String(Math.round(Number(json.bpm)));
  renderAudio();
}

function onBeat(json) {
  if (headMode !== 'music') return;
  const bpm = Number(json.bpm);
  if (Number.isFinite(bpm) && bpm > 0) bpmValue.textContent = String(Math.round(bpm));
  for (const [node, timerName] of [[bpmBadge, 'badge'], [brandCat, 'logo']]) {
    if (!node) continue;
    node.classList.remove('is-beating');
    void node.offsetWidth;
    node.classList.add('is-beating');
    const timer = timerName === 'badge' ? beatResetTimer : logoBeatResetTimer;
    clearTimeout(timer);
    const reset = setTimeout(() => node.classList.remove('is-beating'), 210);
    if (timerName === 'badge') beatResetTimer = reset;
    else logoBeatResetTimer = reset;
  }
}

for (const btn of headOptions) {
  btn.addEventListener('click', () => requestHeadMode(btn.dataset.headOption, btn));
}

for (const btn of charOptions) {
  btn.addEventListener('click', () => requestSkin(btn.dataset.charOption, btn));
}

if (audioDeviceSelect) {
  audioDeviceSelect.addEventListener('change', () => {
    const value = audioDeviceSelect.value;
    fetch(`/api/settings?audioDevice=${encodeURIComponent(value)}`, { cache: 'no-store' })
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((json) => {
        applySettings(json);
        showSettingsError('');
      })
      .catch((err) => {
        showSettingsError(t('Could not change the audio device, please try again.'));
        appendInfo(t('settings'), t('changing the device failed: {error}', { error: err.message }), 'err');
      });
  });
}

function requestSettings(choice, button) {
  const query =
    choice === 'off'
      ? 'bgWhite=0'
      : `bgWhite=1&bgStyle=${encodeURIComponent(choice)}`;
  const reqId = ++settingsReq;
  if (button) button.classList.add('is-pending');

  fetch(`/api/settings?${query}`, { cache: 'no-store' })
    .then((res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return res.json();
    })
    .then((json) => {
      if (reqId !== settingsReq) return;
      applySettings(json);
      showSettingsError('');
    })
    .catch((err) => {
      if (reqId !== settingsReq) return;
      showSettingsError(t('Could not save to the app, please try again.'));
      appendInfo(t('settings'), t('changing the background failed: {error}', { error: err.message }), 'err');
    })
    .finally(() => {
      if (button) button.classList.remove('is-pending');
    });
}

for (const btn of bgOptions) {
  btn.addEventListener('click', () => {
    const choice = btn.dataset.bgOption;
    if (choice !== 'off' && choice !== 'card' && choice !== 'sticker') return;
    requestSettings(choice, btn);
  });
}

setBgWhite(false);
setBgStyle('sticker');
renderCharChoice();
renderHeadChoice();
renderStrengths();
renderAudio();
showSettingsError('');

/* WP12 — character thumbnails + Card/Sticker previews follow the selected skin.
 * Shared BongoAssets merges child skins over default and lists each image URL.
 */
const CHAR_LAYERS = ['cat_body', 'face_idle', 'desk', 'paw_L_up', 'paw_R_up'];
const BG_THUMB_NAMES = ['bg_white_card', 'bg_white_sticker', ...CHAR_LAYERS];
const skinDescriptorCache = new Map();
const skinImageCache = new Map();
let charThumbSeq = 0;
let bgThumbSeq = 0;

function fetchSkinJsonFile(url) {
  return fetch(url, { cache: 'no-store' }).then((res) => {
    if (!res.ok) throw new Error(`GET ${url} -> ${res.status}`);
    return res.json();
  });
}

function loadSkinDescriptor(name) {
  if (skinDescriptorCache.has(name)) return skinDescriptorCache.get(name);
  const promise = (async () => {
    const raw = await fetchSkinJsonFile(BongoAssets.skinJsonUrl(name));
    let base = null;
    if (raw && raw.extends === 'default' && name !== 'default') {
      base = await fetchSkinJsonFile(BongoAssets.skinJsonUrl('default'));
    }
    const merged = BongoAssets.mergeSkin(raw, base);
    const urls = new Map();
    for (const entry of BongoAssets.list(name, raw)) urls.set(entry.name, entry.url);
    return { name, raw, merged, urls };
  })();
  skinDescriptorCache.set(name, promise);
  promise.catch(() => skinDescriptorCache.delete(name));
  return promise;
}

function loadCachedImage(url) {
  if (!url) return Promise.resolve(null);
  if (skinImageCache.has(url)) return skinImageCache.get(url);
  const promise = new Promise((resolve) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => resolve(null);
    image.src = url;
  });
  skinImageCache.set(url, promise);
  return promise;
}

async function loadSkinImages(descriptor, names) {
  const images = new Map();
  const missing = [];
  await Promise.all(names.map(async (name) => {
    const image = await loadCachedImage(descriptor.urls.get(name));
    if (image) images.set(name, image);
    else missing.push(name);
  }));
  return { images, missing };
}

function validHeadClip(clip) {
  return Array.isArray(clip) && clip.length >= 3 && clip.every(
    (pt) => Array.isArray(pt) && pt.length >= 2 &&
      Number.isFinite(Number(pt[0])) && Number.isFinite(Number(pt[1]))
  );
}

function traceHeadClip(ctx, clip) {
  ctx.beginPath();
  clip.forEach((pt, i) => {
    const x = Number(pt[0]);
    const y = Number(pt[1]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.closePath();
  ctx.clip();
}

function paintComposite(ctx, canvas, merged, images, bgStyle) {
  const W = Array.isArray(merged.canvas) && merged.canvas.length === 2
    ? Number(merged.canvas[0]) || 1600
    : 1600;
  const H = Array.isArray(merged.canvas) && merged.canvas.length === 2
    ? Number(merged.canvas[1]) || 900
    : 900;
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = 'high';
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = '#23252A';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.scale(canvas.width / W, canvas.height / H);
  if (bgStyle) {
    const bg = images.get(`bg_white_${bgStyle}`);
    if (bg) ctx.drawImage(bg, 0, 0);
    else {
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(0, 0, W, H);
    }
  }
  const clip = merged.head && merged.head.clip;
  ctx.save();
  if (validHeadClip(clip)) traceHeadClip(ctx, clip);
  const body = images.get('cat_body');
  if (body) ctx.drawImage(body, 0, 0);
  const face = images.get('face_idle');
  if (face) ctx.drawImage(face, 0, 0);
  ctx.restore();
  for (const name of ['desk', 'paw_L_up', 'paw_R_up']) {
    const img = images.get(name);
    if (img) ctx.drawImage(img, 0, 0);
  }
  ctx.restore();
}

async function paintCharacterThumb(btn, seq) {
  const name = btn.dataset.charOption;
  const canvas = btn.querySelector('canvas');
  const missingEl = btn.querySelector('.char-missing');
  if (!canvas) return;
  const markMissing = (isMissing) => {
    btn.classList.toggle('is-missing', isMissing);
    if (missingEl) missingEl.hidden = !isMissing;
  };
  let descriptor;
  try {
    descriptor = await loadSkinDescriptor(name);
  } catch (err) {
    if (seq === charThumbSeq) markMissing(true);
    return;
  }
  const declared = descriptor.raw && Array.isArray(descriptor.raw.files)
    ? descriptor.raw.files.filter((n) => typeof n === 'string' && n)
    : [];
  const checkNames = Array.from(new Set([...CHAR_LAYERS, ...declared]));
  const { images, missing } = await loadSkinImages(descriptor, checkNames);
  if (seq !== charThumbSeq) return;
  if (missing.length) {
    const ctx = canvas.getContext('2d');
    if (ctx) ctx.clearRect(0, 0, canvas.width, canvas.height);
    markMissing(true);
    return;
  }
  markMissing(false);
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  paintComposite(ctx, canvas, descriptor.merged, images, null);
  canvas.dataset.ready = 'true';
}

function paintCharacterThumbnails() {
  const seq = ++charThumbSeq;
  for (const btn of charOptions) {
    paintCharacterThumb(btn, seq).catch((err) => {
      console.warn('[monitor] character thumbnail failed', err);
    });
  }
}

async function paintBgThumbnails() {
  const seq = ++bgThumbSeq;
  let descriptor = null;
  let fallback = null;
  try {
    descriptor = await loadSkinDescriptor(skin);
  } catch (err) {
    descriptor = null;
  }
  try {
    fallback = await loadSkinDescriptor('default');
  } catch (err) {
    fallback = null;
  }
  if (seq !== bgThumbSeq) return;
  if (!descriptor) descriptor = fallback;
  if (!descriptor) return;

  const primary = await loadSkinImages(descriptor, BG_THUMB_NAMES);
  const fallbackImages = fallback && fallback !== descriptor
    ? (await loadSkinImages(fallback, BG_THUMB_NAMES)).images
    : new Map();
  if (seq !== bgThumbSeq) return;

  const images = new Map();
  for (const name of BG_THUMB_NAMES) {
    const img = primary.images.get(name) || fallbackImages.get(name) || null;
    if (img) images.set(name, img);
  }

  for (const canvas of document.querySelectorAll('[data-bg-thumb]')) {
    const style = canvas.dataset.bgThumb;
    const ctx = canvas.getContext('2d');
    if (!ctx) continue;
    paintComposite(ctx, canvas, descriptor.merged, images, style);
    canvas.dataset.ready = 'true';
  }
}

paintCharacterThumbnails();
paintBgThumbnails().catch((err) => {
  console.error('[monitor] thumbnail rendering failed', err);
});

/* preview-only background behind the iframe (never sent to the helper) */

const previewFrame = document.getElementById('preview-frame');
const previewBtns = Array.from(document.querySelectorAll('[data-preview-bg]'));

function setPreviewBg(mode, persist) {
  const next = mode === 'light' || mode === 'checker' ? mode : 'dark';
  if (previewFrame) previewFrame.dataset.bg = next;
  for (const btn of previewBtns) {
    const on = btn.dataset.previewBg === next;
    btn.classList.toggle('is-active', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  }
  if (persist) storageSet(STORAGE_KEYS.previewBg, next);
}

for (const btn of previewBtns) {
  btn.addEventListener('click', () => setPreviewBg(btn.dataset.previewBg, true));
}

setPreviewBg(storageGet(STORAGE_KEYS.previewBg) || 'dark', false);

/* OBS URL + copy */

const overlayUrlInput = document.getElementById('overlay-url');
const copyBtn = document.getElementById('copy-url-btn');
const copyFeedback = document.getElementById('copy-feedback');
const overlayUrl = `${window.location.origin}/overlay`;

if (overlayUrlInput) {
  overlayUrlInput.value = overlayUrl;
  overlayUrlInput.addEventListener('focus', () => overlayUrlInput.select());
}

let copyResetTimer = null;

function setCopyFeedback(text, tone) {
  if (!copyFeedback) return;
  copyFeedback.textContent = text;
  copyFeedback.classList.toggle('is-ok', tone === 'ok');
  copyFeedback.classList.toggle('is-err', tone === 'err');
}

function legacyCopy(input) {
  if (!input) return false;
  input.focus();
  input.select();
  try {
    input.setSelectionRange(0, input.value.length);
  } catch (err) {
    /* ignore */
  }
  try {
    return document.execCommand('copy');
  } catch (err) {
    return false;
  }
}

async function copyOverlayUrl() {
  const text = overlayUrlInput ? overlayUrlInput.value : overlayUrl;
  let ok = false;

  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      ok = true;
    }
  } catch (err) {
    ok = false;
  }
  if (!ok) ok = legacyCopy(overlayUrlInput);

  clearTimeout(copyResetTimer);
  if (ok) {
    copyBtn.textContent = t('Copied ✓');
    copyBtn.classList.remove('is-copied');
    void copyBtn.offsetWidth;
    copyBtn.classList.add('is-copied');
    setCopyFeedback(t('URL copied to the clipboard.'), 'ok');
  } else {
    copyBtn.classList.remove('is-copied');
    if (overlayUrlInput) {
      overlayUrlInput.focus();
      overlayUrlInput.select();
    }
    setCopyFeedback(t('Could not copy automatically. The URL is selected, press Ctrl+C.'), 'err');
  }

  copyResetTimer = setTimeout(() => {
    copyBtn.textContent = t('Copy');
    copyBtn.classList.remove('is-copied');
    setCopyFeedback('', '');
  }, 1500);
}

if (copyBtn) copyBtn.addEventListener('click', copyOverlayUrl);

/* diagnostics open/closed, remembered in localStorage */

const diagCard = document.getElementById('diagnostics');
const diagToggle = document.getElementById('diag-toggle');
const diagBody = document.getElementById('diag-body');
const diagState = document.getElementById('diag-state');

let diagHideTimer = null;
let diagOpenFrame = null;

function setDiagOpen(open, persist) {
  if (!diagToggle || !diagBody) return;
  clearTimeout(diagHideTimer);
  if (diagOpenFrame) cancelAnimationFrame(diagOpenFrame);
  diagToggle.setAttribute('aria-expanded', open ? 'true' : 'false');
  if (open) {
    diagBody.hidden = false;
    diagOpenFrame = requestAnimationFrame(() => {
      diagOpenFrame = null;
      if (diagToggle.getAttribute('aria-expanded') === 'true') diagCard.classList.add('is-open');
    });
  } else {
    if (diagCard) diagCard.classList.remove('is-open');
    diagHideTimer = setTimeout(() => {
      if (diagToggle.getAttribute('aria-expanded') !== 'true') diagBody.hidden = true;
    }, 230);
  }
  if (diagState) diagState.textContent = open ? t('Collapse') : t('Open');
  if (persist) storageSet(STORAGE_KEYS.diagOpen, open ? '1' : '0');
}

if (diagToggle) {
  diagToggle.addEventListener('click', () => setDiagOpen(diagToggle.getAttribute('aria-expanded') !== 'true', true));
}

setDiagOpen(storageGet(STORAGE_KEYS.diagOpen) === '1', false);

/* ------------------------------------------------------------------ */
/* SSE                                                                 */
/* ------------------------------------------------------------------ */

function ingest(msg) {
  if (!msg || typeof msg !== 'object' || typeof msg.type !== 'string') return;

  if (msg.type === 'ev') {
    noteControlTraffic();
    totalEvents += 1;
    evSecond += 1;
    totalEl.textContent = String(totalEvents);
    lastEventEl.textContent = t('last event: t={t} ms · {id}', { t: fmtTime(msg.t), id: msg.id });

    if (msg.kind === 'abs' || msg.kind === 'btn' || msg.kind === 'rel' || msg.kind === 'touch') {
      applyControl(msg.id, msg.kind, msg.v, msg);
    }
    logEvent(msg);
    return;
  }

  if (msg.type === 'snapshot') {
    const controls = msg.controls && typeof msg.controls === 'object' ? msg.controls : {};
    const entries = Object.entries(controls);
    for (const [id, value] of entries) {
      const spec = SPEC.get(id);
      if (spec) applyControl(id, spec.kind, value, msg);
      else applyControl(id, 'abs', value, msg);
    }
    if (msg.settings && typeof msg.settings === 'object') applySettings(msg.settings);
    if (msg.audio && typeof msg.audio === 'object') applyAudio(msg.audio);
    if (entries.length > 0) noteControlTraffic();
    factSnapshot.textContent = String(entries.length);
    appendInfo('snapshot', `snapshot · ${entries.length} control`);
    return;
  }

  if (msg.type === 'settings') {
    applySettings(msg);
    const on = !!msg.bgWhite;
    const style = msg.bgStyle === 'card' ? 'card' : 'sticker';
    appendInfo(t('settings'), t('settings · background={bg} · bob={head} · idle={idle}% · music={music}%', { bg: on ? style : t('off'), head: headMode, idle: Math.round(idleStrength * 100), music: Math.round(musicStrength * 100) }), on ? 'ok' : '');
    return;
  }

  if (msg.type === 'audio') {
    applyAudio(msg);
    return;
  }

  if (msg.type === 'beat') {
    onBeat(msg);
    return;
  }

  if (msg.type === 'device') {
    setDevice(msg);
    appendInfo(
      t('deck'),
      `${msg.connected ? t('device connected') : t('device disconnected')}${msg.name ? ` · ${msg.name}` : ''}`,
      msg.connected ? 'ok' : 'bad',
    );
    return;
  }

  appendInfo('event', `unknown message type: ${msg.type}`, 'err');
}

function connectEvents() {
  setAppState('wait');
  let source;
  try {
    source = new EventSource('/events');
  } catch (err) {
    setAppState('lost');
    appendInfo('sse', t('EventSource error: {error}', { error: err.message }), 'bad');
    return;
  }

  source.onopen = () => {
    setAppState('live');
    lastDataAt = performance.now();
    if (sseRetries > 0) appendInfo('sse', t('reconnected to /events'), 'ok');
  };

  source.onerror = () => {
    sseRetries += 1;
    factReconnects.textContent = String(sseRetries);
    setAppState('lost');
    if (sseRetries === 1) {
      appendInfo(
        'sse',
        t('lost /events. Is bongodj.exe or replay.js running?'),
        'err',
      );
    }
  };

  source.onmessage = (event) => {
    lastDataAt = performance.now();
    let msg;
    try {
      msg = JSON.parse(event.data);
    } catch (err) {
      appendInfo('sse', t('bad JSON from /events: {error}', { error: err.message }), 'err');
      return;
    }
    try {
      ingest(msg);
    } catch (err) {
      console.error('[monitor] ingest failed', err, msg);
      appendInfo('sse', t('ingest error: {error}', { error: err.message }), 'err');
    }
  };

  window.addEventListener('pagehide', () => source.close(), { once: true });
}

/* ------------------------------------------------------------------ */
/* animation / stats loops                                             */
/* ------------------------------------------------------------------ */

let frames = 0;
let fpsAt = performance.now();

function frame(now) {
  frames += 1;
  if (dirty.size) flush();
  if (now - fpsAt >= 500) {
    fpsEl.textContent = String(Math.round((frames * 1000) / (now - fpsAt)));
    frames = 0;
    fpsAt = now;
  }
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);

setInterval(() => {
  const now = performance.now();
  const dt = Math.max(0.001, (now - lastTick) / 1000);
  const instant = evSecond / dt;
  eps = eps * 0.4 + instant * 0.6;
  epsEl.textContent = eps.toFixed(1);
  evSecond = 0;
  lastTick = now;

  renderAudio();
  const seconds = Math.floor((now - startedAt) / 1000);
  uptimeEl.textContent = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}, 1000);

setInterval(() => {
  if (!deviceSeen && performance.now() - startedAt > 3000) {
    deviceValue.textContent = t('No deck connected');
  }
  if (!lastDataAt) {
    sseDetail.textContent = t('no data yet');
    return;
  }
  const age = (performance.now() - lastDataAt) / 1000;
  sseDetail.textContent = t('last data {age}s ago · retries {n}', { age: age.toFixed(1), n: sseRetries });
}, 1000);

connectEvents();
