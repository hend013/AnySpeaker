// Run hours of audio through the production player without sleeping or
// retaining a trace. Each phone has a separate rendering and arrival clock.
// node --expose-gc tests/soak.cjs [hours per scenario]
const assert = require('node:assert/strict');
const { Playout } = require('./player-source.cjs');

const hours = Number(process.argv[2] ?? 2);
assert(Number.isFinite(hours) && hours >= 1 / 30, 'Simulate at least two minutes per scenario');
const packets = Math.ceil(hours * 360000); // 10 ms stereo packets

function retainedBytes() {
  global.gc?.();
  const {heapUsed, arrayBuffers} = process.memoryUsage();
  return heapUsed + arrayBuffers;
}

function soak(preset, hz, ppm) {
  const pending = [];
  let allocated = 0, end = 0, peakQueue = 0, peakSources = 0, initialBytes;
  const ctx = {
    currentTime: 0, state: 'running', sampleRate: hz,
    createBuffer(channels, frames) {
      allocated++;
      const data = Array.from({length: channels}, () => new Float32Array(frames));
      return {length: frames, getChannelData: i => data[i]};
    },
    createBufferSource() {
      return {
        connect() {},
        stop() { this.stopped = true; },
        start(at, offset, duration) {
          const start = Math.round(at * hz);
          if (end) assert.equal(start, end, 'Gap or overlap between scheduled sources');
          assert(start >= Math.round(ctx.currentTime * hz), 'Source scheduled in the past');
          end = start + (duration === undefined ? this.buffer.length : Math.round(duration * hz));
          this.end = end;
          pending.push(this);
        },
      };
    },
  };
  const player = new Playout(ctx, preset);
  const input = new Int16Array(480 * 2);
  let wall = 0, tick = 0;
  player.beginReport(0);
  for (let i = 0; i < packets; i++) {
    // Deterministic jitter plus a short burst every 17 s. Delayed packets
    // arrive in order. The rendering clock advances in 128-frame quanta.
    const pc = i * 10;
    wall = Math.max(wall, pc + (i % 1700 === 1699 ? 18 : (i * 17) % 6));
    const frame = Math.floor(wall * .001 * (1 + ppm / 1e6) * hz / 128) * 128;
    ctx.currentTime = frame / hz;
    while (pending.length && (pending[0].stopped || pending[0].end <= frame)) {
      const source = pending.shift();
      source.onended?.();
    }
    while (tick <= wall) {
      player.tick(tick);
      tick += 100;
    }
    // Cross both 32-bit sequence and sender timestamp wrap during the run.
    player.receive((i - 1000) >>> 0, 40, 0);
    player.push(input, (pc - 30000) >>> 0, 0, wall, preset === 48 ? 10 : null);
    if (i % 500 === 499) player.takeReport(wall);
    if (i === 5999) initialBytes = retainedBytes();
    peakQueue = Math.max(peakQueue, player.queued);
    peakSources = Math.max(peakSources, pending.length);
  }
  const growth = retainedBytes() - initialBytes;
  const queueMs = Math.round(player.queued * 1000);
  console.log({hours, preset, hz, ppm, packets, queueMs,
    peakMs: Math.round(peakQueue * 1000), peakSources, allocated,
    retainedKiB: global.gc ? Math.round(growth / 1024) : undefined});
  assert.equal(player.gaps, 0);
  assert.equal(player.resets, 0);
  assert.equal(player.discarded, 0);
  assert.equal(player.skipped, 0);
  assert(end > ctx.currentTime * hz, 'Playback stopped');
  assert(peakSources < 24 && allocated < 24, 'Web Audio buffers grew without bound');
  assert(peakQueue * 1000 < preset + 40 && Math.abs(queueMs - preset) < 40, 'Clock drift');
  if (global.gc) assert(growth < 8 * 1024 * 1024, 'Retained over 8 MiB since warm-up');
}

soak(48, 44100, 1000);
soak(125, 48000, -1000);
