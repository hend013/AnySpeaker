// Exercise the browser's actual worker script with a controlled socket and clock.
const assert = require('node:assert/strict');
const vm = require('node:vm');
const { read, page, scripts, MusicDecoder } = require('./player-source.cjs');
const opus = new WebAssembly.Module(read('assets/opus.wasm'));
const js = scripts(page());
// Use the page's hoisted functions without starting the UI or pairing socket.
const workerSource = Function("'use strict'; return adaptiveWorkerSource();\n" + js)();

function start(format, video) {
  const sent = [], posted = [];
  const url = 'ws://localhost:8090/mock-stream', protocol = 'anyspeaker-v3';
  let now = 0, socket, tick;
  const scope = {
    WebSocket: class {
      readyState = 1;
      bufferedAmount = 0;
      constructor(address, version) {
        assert.equal(address, url);
        assert.equal(version, protocol);
        socket = this;
      }
      send(text) { sent.push(text); }
      close() { this.readyState = 3; }
    },
    setInterval(fn, ms) { assert.equal(ms, 100); tick = fn; return fn; },
    clearInterval() { tick = null; },
    performance: { now: () => now },
    postMessage(data, transfer) { posted.push(structuredClone(data, {transfer})); }
  };
  scope.self = scope;
  vm.runInNewContext(workerSource, scope);
  const send = data => scope.onmessage({data});
  send({url, protocol, format, video, module: format === 'music' ? opus : null});
  assert.equal(socket.binaryType, 'arraybuffer');
  socket.onopen();
  assert.deepEqual(posted.shift(), {open: true});
  return {
    sent, send, posted, socket,
    receive(data, ms = now) {
      now = ms;
      socket.onmessage({data});
      return posted.shift();
    },
    tick(ms) { now = ms; tick(); },
    close(code) { socket.readyState = 3; socket.onclose({code}); }
  };
}

function packet(video, payload, seq, flight = 10, skipped = 0) {
  const offset = video ? 24 : 20;
  const bytes = new ArrayBuffer(offset + payload.length);
  const header = new DataView(bytes);
  [123, 2, seq, flight, skipped].forEach((n, i) => header.setUint32(4 * i, n, true));
  if (video) header.setUint32(20, 11, true);
  new Uint8Array(bytes, offset).set(payload);
  return bytes;
}

// Independent constant-channel FLAC subframes with valid checksums.
const flac = Buffer.from('fff8aa1800ba00123400fedcf114', 'hex');
const pcm = Buffer.from('0080ff7f', 'hex');
const pcm24 = Buffer.from('010000ffffff', 'hex');
for (const video of [false, true]) {
  const ima = Buffer.alloc(video ? 512 : 1024);
  ima.writeInt16LE(-123, 0);
  ima.writeInt16LE(456, 4);
  for (const [format, payload, frames, left, right] of [
    ['ima', ima, ima.length - 7, -123, 456],
    ['pcm', pcm, 1, -32768, 32767],
    ['pcm24', pcm24, 1, 1 / 256, -1 / 256],
    ['flac', flac, 1024, 0x1234, -292]
  ]) {
    const worker = start(format, video);
    // Sending two blocks catches accidental detachment of reusable decoder memory.
    for (let seq = 1; seq <= 2; seq++) {
      const block = worker.receive(packet(video, payload, seq));
      assert.equal(block.seq, seq);
      assert.equal(block.pcMs, 123);
      assert.equal(block.dispatchMs, 2);
      assert.equal(block.ageMs, video ? 11 : null);
      assert.equal(block.flightMs, 10);
      assert.equal(block.byteLength, (video ? 24 : 20) + payload.length);
      assert.equal(block.sound, format !== 'pcm24');
      assert.equal(block.samples.length, frames * 2);
      assert.deepEqual(Array.from(block.samples.slice(0, 2)), [left, right], format);
    }
  }
}

// A synthetic 10 ms CELT packet that produces different samples on consecutive
// decodes. Sequence wrap keeps the history. A gap or a skip must reset it.
const frame = Buffer.alloc(240);
frame[0] = 0xf4;
const decoder = new MusicDecoder(opus);
const first = decoder.decode(frame).slice(), second = decoder.decode(frame).slice();
assert.notDeepEqual(first, second);
const music = start('music', true);
for (const [seq, skipped, expected] of [
  [0xffffffff, 0, first], [0, 0, second], [2, 0, first], [3, 480, first]
]) {
  const block = music.receive(packet(true, frame, seq, 10, skipped));
  assert.equal(block.skipped, skipped);
  assert.deepEqual(block.samples, expected);
}

// No page timer runs here. The worker must service receipt requests and
// send cumulative receipts even if all frames arrive in a single burst.
const video = start('pcm', true);
video.receive('ack?');
assert.deepEqual(video.sent, []);
for (let seq = 0; seq <= 4; seq++) video.receive(packet(true, pcm, seq), seq * 10);
assert.deepEqual(video.sent, ['ack:0', 'ack:4']);
for (let seq = 5; seq <= 8; seq++) video.receive(packet(true, pcm, seq, 150));
assert.deepEqual(video.sent, ['ack:0', 'ack:4', 'ack:7']);
assert.equal(video.receive('ack?'), undefined);
assert.equal(video.sent.at(-1), 'ack:8');

// Once the page falls behind, neither a heartbeat nor an urgent receipt
// should bypass PC flow control. Resume as soon as enough credit returns.
for (const video of [false, true]) {
  const worker = start('pcm', video);
  const limit = video ? 12 : 24;
  const tenMs = Buffer.alloc(480 * 4);
  for (let seq = 0; seq < limit + 5; seq++)
    worker.receive(packet(video, tenMs, seq), seq * 10);
  const sent = worker.sent.length;
  worker.receive('ack?');
  worker.tick(500);
  worker.send('ping:1');
  worker.send({consumed: 4 * 480});
  assert.deepEqual(worker.sent.slice(sent), ['ping:1']);
  worker.send({consumed: 4 * 480});
  assert.equal(worker.sent.at(-1), 'ack:' + (limit + 4));
}

const regular = start('pcm', false);
regular.receive(packet(false, pcm, 15), 0);
regular.receive(packet(false, pcm, 16), 50);
regular.receive(packet(false, pcm, 17), 80);
regular.receive(packet(false, pcm, 18), 90);
assert.deepEqual(regular.sent, ['ack:15', 'ack:17']);
regular.tick(200);
assert.equal(regular.sent.at(-1), 'ack:18');
regular.socket.bufferedAmount = 5000;
regular.send('diag:{}');
assert.equal(regular.sent.at(-1), 'ack:18');
regular.send('media:next');
assert.equal(regular.sent.at(-1), 'media:next');
regular.socket.bufferedAmount = 0;
regular.send('diag:{}');
assert.equal(regular.sent.at(-1), 'diag:{}');
assert.equal(regular.receive('stopped'), 'stopped');
regular.close(4001);
assert.deepEqual(regular.posted, [{closed: 4001}]);

const invalid = start('flac', false);
assert.deepEqual(invalid.receive(packet(false, flac.subarray(0, -1), 1)), {invalid: true});
assert.deepEqual(invalid.sent, []);
console.log('Adaptive worker codecs, decoder resets, acknowledgements and controls passed');
