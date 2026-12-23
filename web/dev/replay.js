#!/usr/bin/env node
'use strict';

/**
 * replay.js — fake BongoDJ helper for development.
 *
 *   node web/dev/replay.js [file.jsonl] [--port 7777] [--loop] [--speed 1]
 *
 * Serves the project statically and replays a JSONL event log over SSE at
 * http://127.0.0.1:7777/events, with the same wire format as the Rust helper
 * (PLAN.md §4).  No npm dependencies.
 *
 * Static routes:
 *   /                    -> 302 /monitor
 *   /overlay             -> web/overlay/index.html
 *   /overlay/<path>      -> web/overlay/<path>
 *   /monitor             -> web/monitor/index.html
 *   /monitor/<path>      -> web/monitor/<path>
 *   /<path>              -> <project root>/<path>   (traversal blocked)
 */

const http = require('http');
const fs = require('fs');
const path = require('path');
const { URL } = require('url');

const DEFAULT_PORT = 7777;
const DEFAULT_FILE = path.join(__dirname, 'fixtures', 'synthetic.jsonl');
const ROOT = path.resolve(__dirname, '..', '..'); // parent of web/
const PING_MS = 15000;
const SKIN_IDS = ['default', 'miku', 'hutao', 'cheems'];

/* ------------------------------------------------------------------ */
/* CLI                                                                 */
/* ------------------------------------------------------------------ */

function usage() {
  const text = [
    'Usage: node web/dev/replay.js [file.jsonl] [options]',
    '',
    '  file.jsonl      fixture to replay (default: web/dev/fixtures/synthetic.jsonl)',
    '  --port <n>      HTTP port (default: 7777)',
    '  --loop          restart the fixture after the last event',
    '  --speed <x>     playback speed multiplier (default: 1)',
    '  --skin <id>     initial settings.skin: default|miku|hutao|cheems',
    '  --help          show this help',
    '',
    'Endpoints: /monitor  /overlay  /events  /<static path>',
  ].join('\n');
  console.log(text);
}

function fail(message) {
  console.error(`[replay] ${message}`);
  process.exit(1);
}

function parseArgs(argv) {
  const opts = { file: null, port: DEFAULT_PORT, loop: false, speed: 1, skin: 'default' };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      usage();
      process.exit(0);
    } else if (arg === '--loop') {
      opts.loop = true;
    } else if (arg === '--port') {
      opts.port = Number(argv[++i]);
    } else if (arg.startsWith('--port=')) {
      opts.port = Number(arg.slice('--port='.length));
    } else if (arg === '--speed') {
      opts.speed = Number(argv[++i]);
    } else if (arg.startsWith('--speed=')) {
      opts.speed = Number(arg.slice('--speed='.length));
    } else if (arg === '--skin') {
      opts.skin = argv[++i];
    } else if (arg.startsWith('--skin=')) {
      opts.skin = arg.slice('--skin='.length);
    } else if (arg.startsWith('-')) {
      fail(`unknown option: ${arg} (try --help)`);
    } else if (!opts.file) {
      opts.file = arg;
    } else {
      fail(`unexpected argument: ${arg}`);
    }
  }
  if (!Number.isInteger(opts.port) || opts.port < 1 || opts.port > 65535) {
    fail(`invalid --port: ${opts.port}`);
  }
  if (!Number.isFinite(opts.speed) || opts.speed <= 0) {
    fail(`invalid --speed: ${opts.speed}`);
  }
  if (!SKIN_IDS.includes(opts.skin)) {
    fail(`invalid --skin: ${opts.skin} (expected ${SKIN_IDS.join('|')})`);
  }
  return opts;
}

/* ------------------------------------------------------------------ */
/* fixture loading                                                     */
/* ------------------------------------------------------------------ */

function loadFixture(file) {
  let raw;
  try {
    raw = fs.readFileSync(file, 'utf8');
  } catch (err) {
    fail(`cannot read fixture "${file}": ${err.message}`);
  }

  const entries = [];
  let lastT = -Infinity;
  const lines = raw.split(/\r?\n/);

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line || line.startsWith('#')) continue;
    let obj;
    try {
      obj = JSON.parse(line);
    } catch (err) {
      fail(`${file}:${i + 1}: invalid JSON: ${err.message}`);
    }
    if (!obj || typeof obj !== 'object' || typeof obj.type !== 'string') {
      fail(`${file}:${i + 1}: missing "type"`);
    }
    if (obj.type === 'ev') {
      if (!Number.isFinite(obj.t)) fail(`${file}:${i + 1}: ev without numeric "t"`);
      if (!Number.isFinite(obj.v)) fail(`${file}:${i + 1}: ev without numeric "v"`);
      if (typeof obj.id !== 'string') fail(`${file}:${i + 1}: ev without "id"`);
      if (obj.t < lastT) fail(`${file}:${i + 1}: "t" is not monotonic`);
      lastT = obj.t;
    }
    entries.push(obj);
  }
  if (!entries.length) fail(`fixture is empty: ${file}`);
  return entries;
}

/* ------------------------------------------------------------------ */
/* runtime state                                                       */
/* ------------------------------------------------------------------ */

const opts = parseArgs(process.argv.slice(2));
const fixturePath = path.resolve(process.cwd(), opts.file || DEFAULT_FILE);
const entries = loadFixture(fixturePath);

const clients = new Set();
const snapshotState = new Map(); // id -> last absolute/button value
const settings = {
  bgWhite: false,
  bgStyle: 'sticker',
  headMode: 'idle',
  audioDevice: '',
  idleStrength: 1,
  musicStrength: 1,
  skin: opts.skin,
  lang: 'en',
};
let lastDevice = null;
let clientSeq = 0;
let stepIndex = 0;
let playTimer = null;
let looping = false;
let lastPlaybackT = 0;

const evCount = entries.filter((e) => e.type === 'ev').length;
const lastT = entries.reduce((m, e) => (Number.isFinite(e.t) ? Math.max(m, e.t) : m), 0);

function sendJson(res, obj) {
  if (res.writableEnded || res.destroyed) {
    clients.delete(res);
    return;
  }
  try {
    res.write(`data: ${JSON.stringify(obj)}\n\n`);
  } catch (err) {
    clients.delete(res);
    try {
      res.destroy();
    } catch (destroyErr) {
      /* ignore */
    }
  }
}

function broadcast(obj) {
  for (const res of clients) sendJson(res, obj);
}

function snapshotPayload() {
  const controls = {};
  for (const [id, value] of snapshotState) controls[id] = value;
  return { type: 'snapshot', t: 0, controls, settings: { ...settings } };
}

function applyToSnapshot(obj) {
  if (obj.type === 'ev' && (obj.kind === 'abs' || obj.kind === 'btn')) {
    snapshotState.set(obj.id, obj.v);
  }
  if (obj.type === 'settings') {
    if (typeof obj.bgWhite === 'boolean') settings.bgWhite = obj.bgWhite;
    if (obj.bgStyle === 'card' || obj.bgStyle === 'sticker') settings.bgStyle = obj.bgStyle;
    if (['off', 'idle', 'music'].includes(obj.headMode)) settings.headMode = obj.headMode;
    if (typeof obj.audioDevice === 'string') settings.audioDevice = obj.audioDevice;
    for (const key of ['idleStrength', 'musicStrength']) {
      const value = Number(obj[key]);
      if (Number.isFinite(value) && value >= 0 && value <= 3) settings[key] = value;
    }
    if (SKIN_IDS.includes(obj.skin)) settings.skin = obj.skin;
    if (obj.lang === 'en' || obj.lang === 'vi') settings.lang = obj.lang;
  }
}

/* /api/settings: same keys/validation as the Rust helper (CONTRACTS §1, §5). */
function parseSettingsQuery(query) {
  const out = {};
  for (const pair of query.split('&')) {
    if (!pair) continue;
    const eq = pair.indexOf('=');
    const key = eq === -1 ? pair : pair.slice(0, eq);
    const raw = eq === -1 ? '' : pair.slice(eq + 1);
    let value;
    try {
      value = decodeURIComponent(raw.replace(/\+/g, ' '));
    } catch (err) {
      return null;
    }
    if (key === 'bgWhite') {
      const lower = value.toLowerCase();
      if (lower === '1' || lower === 'true') out.bgWhite = true;
      else if (lower === '0' || lower === 'false') out.bgWhite = false;
      else return null;
    } else if (key === 'bgStyle') {
      if (value !== 'card' && value !== 'sticker') return null;
      out.bgStyle = value;
    } else if (key === 'headMode') {
      if (!['off', 'idle', 'music'].includes(value)) return null;
      out.headMode = value;
    } else if (key === 'audioDevice') {
      out.audioDevice = value;
    } else if (key === 'idleStrength' || key === 'musicStrength') {
      const number = value.trim() === '' ? NaN : Number(value);
      if (!Number.isFinite(number) || number < 0 || number > 3) return null;
      out[key] = number;
    } else if (key === 'skin') {
      if (!SKIN_IDS.includes(value)) return null;
      out.skin = value;
    } else if (key === 'lang') {
      if (value !== 'en' && value !== 'vi') return null;
      out.lang = value;
    }
  }
  return out;
}

function sendJsonResponse(res, status, obj, headOnly) {
  const body = JSON.stringify(obj);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    'Access-Control-Allow-Origin': '*',
  });
  if (headOnly) res.end();
  else res.end(body);
}

function handleSettings(req, res, url) {
  const parsed = parseSettingsQuery(url.search ? url.search.slice(1) : '');
  if (!parsed) {
    sendJsonResponse(res, 400, { error: 'invalid settings value' }, req.method === 'HEAD');
    return;
  }
  if (Object.keys(parsed).length > 0) {
    Object.assign(settings, parsed);
    broadcast({ type: 'settings', ...settings });
  }
  sendJsonResponse(res, 200, settings, req.method === 'HEAD');
}

function scheduleNext(delayMs) {
  playTimer = setTimeout(step, Math.max(0, delayMs / opts.speed));
}

function step() {
  playTimer = null;
  if (stepIndex >= entries.length) {
    if (!opts.loop) {
      console.log('[replay] fixture finished (pass --loop to repeat)');
      return;
    }
    if (!looping) {
      looping = true;
      console.log('[replay] fixture finished — looping');
    }
    stepIndex = 0;
    lastPlaybackT = 0;
    scheduleNext(500);
    return;
  }

  const current = entries[stepIndex];
  if (current.type === 'device') lastDevice = current;
  if (Number.isFinite(current.t)) lastPlaybackT = current.t;
  applyToSnapshot(current);
  broadcast(current);
  stepIndex += 1;

  if (stepIndex < entries.length) {
    const next = entries[stepIndex];
    const to = Number.isFinite(next.t) ? next.t : lastPlaybackT;
    scheduleNext(Math.max(0, to - lastPlaybackT));
  } else {
    scheduleNext(0);
  }
}

/* ------------------------------------------------------------------ */
/* HTTP: SSE                                                           */
/* ------------------------------------------------------------------ */

function handleEvents(req, res) {
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { Allow: 'GET, HEAD' });
    res.end('method not allowed\n');
    return;
  }

  res.writeHead(200, {
    'Content-Type': 'text/event-stream; charset=utf-8',
    'Cache-Control': 'no-cache, no-transform',
    Connection: 'keep-alive',
    'X-Accel-Buffering': 'no',
    'Access-Control-Allow-Origin': '*',
  });
  if (req.method === 'HEAD') {
    res.end();
    return;
  }
  if (res.socket) res.socket.setNoDelay(true);

  clientSeq += 1;
  const id = clientSeq;
  clients.add(res);
  console.log(`[replay] sse client #${id} connected (${clients.size} total)`);

  res.write('retry: 1500\n\n');
  sendJson(res, snapshotPayload());
  if (lastDevice) sendJson(res, lastDevice);
  res.write(': connected\n\n');

  const cleanup = () => {
    if (clients.delete(res)) {
      console.log(`[replay] sse client #${id} disconnected (${clients.size} total)`);
    }
  };
  req.on('close', cleanup);
  res.on('close', cleanup);
  res.on('error', cleanup);
}

/* ------------------------------------------------------------------ */
/* HTTP: static files                                                  */
/* ------------------------------------------------------------------ */

const CONTENT_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.htm': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.jsonl': 'application/x-ndjson; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
  '.md': 'text/markdown; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.avif': 'image/avif',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
  '.wasm': 'application/wasm',
  '.wav': 'audio/wav',
  '.mp3': 'audio/mpeg',
  '.ogg': 'audio/ogg',
  '.mp4': 'video/mp4',
};

function contentTypeFor(file) {
  return CONTENT_TYPES[path.extname(file).toLowerCase()] || 'application/octet-stream';
}

function resolveStaticPath(pathname) {
  // Prefix routes: /monitor/* -> web/monitor/*, /overlay/* -> web/overlay/*
  const prefixes = [
    ['/monitor', 'web/monitor'],
    ['/overlay', 'web/overlay'],
  ];
  for (const [prefix, dir] of prefixes) {
    let rest = null;
    if (pathname === prefix) rest = '';
    else if (pathname === `${prefix}/`) rest = '/';
    else if (pathname.startsWith(`${prefix}/`)) rest = pathname.slice(prefix.length);
    if (rest !== null) {
      const rel = rest.replace(/^\/+/, '');
      return path.resolve(ROOT, dir, rel === '' ? 'index.html' : rel);
    }
  }

  let rel = pathname.replace(/^\/+/, '');
  if (rel === '') return null;
  if (pathname.endsWith('/')) rel = `${rel}index.html`;
  return path.resolve(ROOT, rel);
}

function safeResolve(pathname) {
  const target = resolveStaticPath(pathname);
  if (!target) return { error: 404 };
  const rootWithSep = ROOT.endsWith(path.sep) ? ROOT : ROOT + path.sep;
  if (target !== ROOT && !target.startsWith(rootWithSep)) {
    return { error: 403 };
  }
  return { target };
}

function sendError(res, status, message) {
  const body = `${status} ${message}\n`;
  res.writeHead(status, {
    'Content-Type': 'text/plain; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
  });
  if (res.req && res.req.method === 'HEAD') res.end();
  else res.end(body);
}

function serveFile(req, res, target) {
  fs.stat(target, (statErr, stat) => {
    if (statErr) {
      sendError(res, 404, 'not found');
      return;
    }
    if (stat.isDirectory()) {
      const index = path.join(target, 'index.html');
      fs.stat(index, (indexErr, indexStat) => {
        if (indexErr || !indexStat.isFile()) {
          sendError(res, 404, 'not found');
          return;
        }
        sendFile(req, res, index, indexStat);
      });
      return;
    }
    if (!stat.isFile()) {
      sendError(res, 404, 'not found');
      return;
    }
    sendFile(req, res, target, stat);
  });
}

function sendFile(req, res, file, stat) {
  const headers = {
    'Content-Type': contentTypeFor(file),
    'Content-Length': stat.size,
    'Cache-Control': 'no-store',
    'Last-Modified': stat.mtime.toUTCString(),
    'Access-Control-Allow-Origin': '*',
  };
  res.writeHead(200, headers);
  if (req.method === 'HEAD') {
    res.end();
    return;
  }
  const stream = fs.createReadStream(file);
  stream.on('error', () => {
    if (!res.headersSent) sendError(res, 500, 'read error');
    else res.destroy();
  });
  stream.pipe(res);
}

/* ------------------------------------------------------------------ */
/* server                                                              */
/* ------------------------------------------------------------------ */

function hasTraversal(rawUrl) {
  const rawPath = String(rawUrl || '').split('?')[0].split('#')[0];
  let decoded;
  try {
    decoded = decodeURIComponent(rawPath);
  } catch (err) {
    return true;
  }
  // Reject literal ".." segments before the URL parser normalises them away.
  return decoded.split(/[\\/]+/).some((segment) => segment === '..');
}

const server = http.createServer((req, res) => {
  if (hasTraversal(req.url)) {
    sendError(res, 403, 'forbidden');
    return;
  }

  let url;
  try {
    url = new URL(req.url, 'http://127.0.0.1');
  } catch (err) {
    sendError(res, 400, 'bad request');
    return;
  }

  let pathname;
  try {
    pathname = decodeURIComponent(url.pathname);
  } catch (err) {
    sendError(res, 400, 'bad path encoding');
    return;
  }
  if (pathname.includes('\0')) {
    sendError(res, 400, 'bad path');
    return;
  }

  if (pathname === '/events') {
    handleEvents(req, res);
    return;
  }

  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { Allow: 'GET, HEAD' });
    res.end('method not allowed\n');
    return;
  }

  if (pathname === '/api/settings') {
    handleSettings(req, res, url);
    return;
  }

  if (pathname === '/') {
    res.writeHead(302, { Location: '/monitor' });
    res.end();
    return;
  }

  const resolved = safeResolve(pathname);
  if (resolved.error) {
    sendError(res, resolved.error, resolved.error === 403 ? 'forbidden' : 'not found');
    return;
  }
  serveFile(req, res, resolved.target);
});

server.on('error', (err) => {
  if (err.code === 'EADDRINUSE') {
    fail(`port ${opts.port} is already in use (another replay/helper running?)`);
  }
  fail(err.message);
});

server.listen(opts.port, '127.0.0.1', () => {
  const relFixture = path.relative(process.cwd(), fixturePath) || fixturePath;
  console.log('[replay] BongoDJ mock helper');
  console.log(
    `[replay] fixture: ${relFixture} (${entries.length} entries, ${evCount} events, ${(lastT / 1000).toFixed(1)} s)`,
  );
  console.log(`[replay] loop: ${opts.loop ? 'on' : 'off'}   speed: ${opts.speed}x`);
  console.log(`[replay] listening on http://127.0.0.1:${opts.port}`);
  console.log(`[replay]   monitor  http://127.0.0.1:${opts.port}/monitor`);
  console.log(`[replay]   overlay  http://127.0.0.1:${opts.port}/overlay`);
  console.log(`[replay]   events   http://127.0.0.1:${opts.port}/events`);
  scheduleNext(0);
});

const pingTimer = setInterval(() => {
  for (const res of clients) {
    if (res.writableEnded || res.destroyed) {
      clients.delete(res);
      continue;
    }
    try {
      res.write(': ping\n\n');
    } catch (err) {
      clients.delete(res);
    }
  }
}, PING_MS);

function shutdown(signal) {
  console.log(`\n[replay] ${signal} — shutting down`);
  clearInterval(pingTimer);
  if (playTimer) clearTimeout(playTimer);
  for (const res of clients) {
    try {
      res.end();
    } catch (err) {
      /* ignore */
    }
  }
  clients.clear();
  server.close(() => process.exit(0));
  setTimeout(() => process.exit(0), 400).unref();
}

process.on('SIGINT', () => shutdown('SIGINT'));
process.on('SIGTERM', () => shutdown('SIGTERM'));
