// Compare real Adaptive playback with and without its dedicated worker.
// No desktop session, microphone, network peer or external npm packages needed.
// ANYSPEAKER_CHROME=google-chrome-stable node tests/worker-bench.cjs [--smoke]
// Set ANYSPEAKER_BASELINE_PLAYER to a separate src/player directory to test
// an older revision. Otherwise the baseline is this build with Worker hidden.
'use strict';
const assert = require('node:assert/strict');
const { execFileSync, spawn } = require('node:child_process');
const { createHash } = require('node:crypto');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { page, read } = require('./player-source.cjs');

const chrome = process.env.ANYSPEAKER_CHROME || 'chromium';
const smoke = process.argv.includes('--smoke');
const rounds = smoke ? 1 : 3;
const duration = smoke ? 1200 : 4000;
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'anyspeaker-worker-'));
const plans = [];
for (let round = 1; round <= rounds; round++) {
  for (const preset of ['video', 'music']) {
    const step = preset === 'video' ? 10 : 1024 / 48;
    for (const stall of [0, 80]) {
      // Alternate the order so a warm browser does not always favour the worker.
      for (const worker of round % 2 ? [false, true] : [true, false]) {
        plans.push({ round, preset, stall, worker, step,
          warm: Math.ceil(750 / step), count: Math.round(duration / step) });
      }
    }
  }
}

function packets(preset) {
  const opus = preset === 'video';
  const output = opus ? [...read('src/media/music.gst').toString().trim().split(/\s+/), '!', 'fdsink', 'fd=1'] :
      ['flacenc', 'blocksize=1024', '!', 'multifilesink', 'location=' + path.join(profile, 'frame-%04d')];
  const data = execFileSync('gst-launch-1.0', ['-q', 'audiotestsrc', 'wave=sine', 'volume=0.5',
      'samplesperbuffer=' + (opus ? 480 : 1024), 'num-buffers=100', '!',
      'audio/x-raw,rate=48000,format=S16LE,channels=2', '!', ...output]);
  if (opus) {
    assert(data.length >= 24000 && data.length % 240 === 0);
    return Array.from({ length: 100 }, (_, i) => data.subarray(i * 240, i * 240 + 240));
  }
  const frames = fs.readdirSync(profile).filter(f => f.startsWith('frame-')).sort()
      .map(f => fs.readFileSync(path.join(profile, f))).filter(b => b[0] === 255 && b[1] === 248);
  assert.equal(frames.length, 100);
  return frames;
}

// Runs in the page after its scripts, before the asynchronous pairing reply.
function measure({ worker, preset, warm, count, stall, step }) {
  document.getElementById(preset).click();
  // Include worker startup and decoder preparation in a separate measurement.
  // Restore the unwrapped scheduler before timing steady-state callbacks.
  const startPage = performance.now(), push = Playout.prototype.push;
  let startupMs;
  Playout.prototype.push = function(...args) {
    push.apply(this, args);
    if (this.active.size) {
      startupMs = performance.now() - startPage;
      Playout.prototype.push = push;
    }
  };
  const post = data => fetch('/result', { method: 'POST', body: JSON.stringify(data) })
      .then(response => response.text()).then(next => { if (next) location.replace(next); });
  window.onerror = message => post({ error: String(message) });
  document.getElementById('toggle').click();
  const ready = setInterval(() => {
    if (!ws?.onmessage || !player || player.lastSeq === null) return;
    clearInterval(ready);
    let stalls = 0, startGaps, startEmpty, clock, mainMs = 0, queuedMs = 0, seen = 0;
    // Include the worker bridge and the return of flow-control credit in
    // the main-thread timing. Neither worker CPU nor browser audio rendering
    // is included in this event-handler measurement.
    const receiver = ws.worker || ws;
    const handle = receiver.onmessage;
    receiver.onmessage = function(event) {
      const start = performance.now();
      if (typeof event.data === 'string') return handle.call(this, event);
      handle.call(this, event);
      const elapsed = performance.now() - start;
      if (!player) return post({ error: info.textContent });
      if (player.lastSeq === warm - 1) {
        if (worker !== !!event.data.samples) return post({ error: 'Unexpected playback path' });
        startGaps = player.gaps;
        startEmpty = player.gapTime;
        clock = ctx.currentTime;
      } else if (player.lastSeq >= warm && player.lastSeq < warm + count) {
        mainMs += elapsed;
        queuedMs += player.queued * 1000;
        seen++;
        // Stall between the same frames in both cases, once per 400 ms of
        // source audio. Exclude the artificial load from mainUs.
        if (stall && seen * step >= 200 + 400 * stalls) {
          stalls++;
          const end = performance.now() + stall;
          while (performance.now() < end) {}
        }
        if (seen === count) {
          const results = { stalls, seen, startupMs, mainUs: 1000 * mainMs / seen, queueMs: queuedMs / seen,
            gaps: player.gaps - startGaps, emptyMs: 1000 * (player.gapTime - startEmpty),
            played: ctx.currentTime - clock, sound: lastSound > 0 };
          // Keep listening past the sample window so the last cumulative ACK is included.
          setTimeout(() => post(results), 300);
        }
      }
    };
  }, 20);
}

// Minimal loopback fixture. Chrome sends only short, masked, single-frame
// text commands for pairing, playback, acknowledgements and heartbeats.
function socketFixture(socket, command) {
  let pending = Buffer.alloc(0);
  socket.on('error', () => socket.destroy());
  socket.on('data', chunk => {
    pending = Buffer.concat([pending, chunk]);
    while (pending.length >= 2) {
      if (pending[0] === 0x88) return socket.end();
      const n = pending[1] & 127;
      if (pending[0] !== 0x81 || !(pending[1] & 128) || n > 125) return socket.destroy();
      if (pending.length < n + 6) return;
      const payload = pending.subarray(6, n + 6);
      for (let i = 0; i < n; i++) payload[i] ^= pending[2 + i % 4];
      pending = pending.subarray(n + 6);
      command(payload.toString());
    }
  });
}

function stream(socket, plan, frames, ackTimes, fail) {
  const { preset, warm, count, step } = plan;
  const text = s => socket.write(Buffer.concat([Buffer.from([0x81, s.length]), Buffer.from(s)]));
  const sent = [];
  let nextAck = 0, epoch, timer;
  socket.on('close', () => clearTimeout(timer));
  function tick() {
    const seq = sent.length;
    const bytes = frames[seq % frames.length];
    const header = Buffer.alloc(4 + (preset === 'video' ? 24 : 20));
    header.writeUInt16BE(0x827e);
    header.writeUInt16BE(header.length - 4 + bytes.length, 2);
    header.writeUInt32LE(Math.round(seq * step), 4);
    header.writeUInt32LE(seq, 12);
    header.writeUInt32LE(Math.floor((seq - nextAck + 1) * step), 16);
    sent.push(performance.now());
    socket.write(Buffer.concat([header, bytes]));
    if (seq % 4 === 0) text('viz:' + 'A'.repeat(40));
    if (seq < warm + count + 250 / step)
      timer = setTimeout(tick, Math.max(1, epoch + (seq + 1) * step - performance.now()));
  }
  socketFixture(socket, message => {
    if (message === 'pair') text('paired:' + 'a'.repeat(32));
    if (message.startsWith('ping:')) text('pong:' + message.slice(5));
    if (message.startsWith('listen:')) {
      if (!message.endsWith(preset === 'video' ? ':video:music' : ':flac') || sent.length)
        return fail(Error('Unexpected playback request: ' + message));
      epoch = performance.now();
      tick();
    }
    if (message.startsWith('ack:')) {
      const now = performance.now(), seq = Number(message.slice(4));
      while (nextAck <= seq && nextAck < sent.length) {
        if (nextAck >= warm && nextAck < warm + count) ackTimes.push(now - sent[nextAck]);
        nextAck++;
      }
    }
  });
}

function baseline() {
  const dir = process.env.ANYSPEAKER_BASELINE_PLAYER;
  if (!dir) return page();
  const file = name => fs.readFileSync(path.join(dir, name), 'utf8');
  return file('index.html').replace(/^\/\* ([a-z]+\.(?:js|css)) \*\/$/gm, (_, f) => file(f))
      .replace('{{header_light}}', read('assets/anyspeaker-panel-light.png').toString('base64'))
      .replace('{{header_dark}}', read('assets/anyspeaker-panel.png').toString('base64'));
}

function summary(results) {
  const rows = [];
  for (const { preset, stall, worker } of plans.filter(p => p.round === 1)) {
    const runs = results.filter(r => r.preset === preset && r.stall === stall && r.worker === worker);
    const median = key => runs.map(r => r[key]).sort((a, b) => a - b)[Math.floor(runs.length / 2)];
    const total = key => runs.reduce((sum, r) => sum + r[key], 0);
    rows.push({ preset, stall, worker, startupMs: median('startupMs'), mainUs: median('mainUs'),
      ackP95Ms: median('ackP95Ms'), queueMs: median('queueMs'),
      totalGaps: total('gaps'), totalEmptyMs: total('emptyMs') });
  }
  return rows;
}

async function run() {
  const frames = { video: packets('video'), music: packets('music') };
  const before = baseline(), after = page();
  const results = [];
  const ack = plans.map(() => []);
  const server = http.createServer((req, res) => {
    const i = results.length;
    const plan = plans[i];
    if (plan && req.url === '/' + i + '/') {
      res.setHeader('Content-Type', 'text/html');
      // Improve the resolution of performance.now() for short callback samples.
      res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
      res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
      const html = plan.worker ? after : before.replace('<script>', '<script>window.Worker = undefined;</script><script>');
      return res.end(html + '<script>(' + measure + ')(' + JSON.stringify(plan) + ')</script>');
    }
    if (req.url.endsWith('/opus.wasm?v=1')) return res.end(read('assets/opus.wasm'));
    if (plan && req.url === '/result' && req.method === 'POST' &&
        req.headers.origin === 'http://' + req.headers.host) {
      let raw = '';
      req.on('data', chunk => { raw += chunk; });
      return req.on('end', () => {
        try {
          const data = JSON.parse(raw);
          assert(!data.error, data.error);
          assert(data.sound && data.startupMs > 0 && data.played > duration / 2000);
          assert.equal(data.seen, plan.count);
          assert.equal(ack[i].length, plan.count);
          assert.equal(data.stalls, plan.stall ? duration / 400 : 0);
          const p95 = ack[i].sort((a, b) => a - b)[Math.ceil(plan.count * .95) - 1];
          const result = { ...plan, ...data, ackP95Ms: p95 };
          results.push(result);
          console.error(plan.round, plan.preset, plan.stall, plan.worker ? 'worker' : 'main',
              'ack p95', p95.toFixed(2), 'ms, callback', data.mainUs.toFixed(2), 'µs, gaps', data.gaps);
          res.end(results.length < plans.length ? '/' + results.length + '/' : '');
          if (results.length === plans.length) done();
        } catch (error) {
          res.end();
          fail(error);
        }
      });
    }
    res.writeHead(404).end();
  });
  let browser, timeout, done, fail;
  const complete = new Promise((resolve, reject) => { done = resolve; fail = reject; });
  const sockets = new Set();
  server.on('upgrade', (req, socket) => {
    const i = results.length;
    if (!plans[i] || req.url !== '/' + i + '-stream' || req.headers.origin !== 'http://' + req.headers.host)
      return socket.destroy();
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    const key = createHash('sha1').update(req.headers['sec-websocket-key'] +
        '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n' +
        'Sec-WebSocket-Protocol: anyspeaker-v3\r\nSec-WebSocket-Accept: ' + key + '\r\n\r\n');
    stream(socket, plans[i], frames[plans[i].preset], ack[i], fail);
  });
  try {
    await new Promise((resolve, reject) => server.on('error', reject).listen(0, '127.0.0.1', resolve));
    const version = execFileSync(chrome, ['--version'], { encoding: 'utf8' }).trim();
    browser = spawn(chrome, ['--headless', '--mute-audio', '--no-first-run', '--disable-gpu',
      '--disable-background-networking', '--password-store=basic', '--autoplay-policy=no-user-gesture-required',
      '--user-data-dir=' + profile, 'http://127.0.0.1:' + server.address().port + '/0/']);
    let log = '';
    browser.stderr.on('data', chunk => { log = (log + chunk).slice(-2000); });
    browser.on('error', fail);
    browser.on('exit', code => fail(Error('Chrome exited ' + code + ': ' + log)));
    let last = -1;
    timeout = setInterval(() => {
      if (results.length === last) fail(Error('Timed out: ' + JSON.stringify(plans[last]) + '\n' + log));
      last = results.length;
    }, duration + 7000);
    await complete;
    const source = process.env.ANYSPEAKER_BASELINE_PLAYER ? 'snapshot' : 'worker disabled';
    console.log(JSON.stringify({ version, source, duration, rounds, summary: summary(results), results }, null, 2));
  } finally {
    clearInterval(timeout);
    for (const socket of sockets) socket.destroy();
    server.close();
    if (browser?.kill()) await new Promise(resolve => browser.once('exit', resolve));
  }
}

run().catch(error => { console.error(error); process.exitCode = 1; })
    .finally(() => fs.rmSync(profile, { recursive: true, force: true, maxRetries: 3 }));
