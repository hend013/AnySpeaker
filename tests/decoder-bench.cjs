// Run via bash tests/signal.sh --bench [trusted baseline checkout].
// Generate and check the audio once, outside the timed sections.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const [folder, baseline] = process.argv.slice(2);
const current = require('./player-source.cjs');
const builds = baseline ?
  [require(path.resolve(baseline, 'tests/player-source.cjs')), current] : [current];

const ima = fs.readFileSync(path.join(folder, 'ima-1024'));
const blocks = Array.from({length: 480}, (_, i) =>
  Uint8Array.from(ima.subarray(i * 1024, (i + 1) * 1024)).buffer);
const frames = fs.readdirSync(folder).filter(name => name.startsWith('packet-')).sort()
  .map(name => new Uint8Array(fs.readFileSync(path.join(folder, name))))
  .filter(bytes => bytes[0] === 255 && bytes[1] === 248);
const pcm = Uint8Array.from({length: 480 * 6}, (_, i) => (i * 107) & 255);

function measure(codec, packets, run) {
  const samples = builds.map(build => ({build, times: []}));
  let expected;
  // Alternate order to spread CPU frequency changes across the two builds.
  for (let round = 0; round < 13; round++) {
    for (const sample of round % 2 ? samples.slice().reverse() : samples) {
      const start = process.cpuUsage();
      const checksum = run(sample.build);
      const elapsed = process.cpuUsage(start);
      expected ??= checksum;
      assert.equal(checksum, expected, codec + ' changed output');
      if (round >= 2) sample.times.push((elapsed.user + elapsed.system) / 1000);
    }
  }
  const medians = samples.map(s => s.times.sort((a, b) => a - b)[5]);
  console.log(codec, {packets, medianCpuMs: medians});
}

measure('IMA', blocks.length * 16, ({decodeIMA}) => {
  let sum = 0;
  for (let i = 0; i < 16; i++) for (const block of blocks) sum += decodeIMA(block, 0)[i];
  return sum;
});
measure('FLAC', frames.length * 36, ({FlacDecoder}) => {
  const decoder = new FlacDecoder();
  let sum = 0;
  for (let i = 0; i < 36; i++) for (const frame of frames) sum += decoder.decode(frame)[i];
  return sum;
});
measure('PCM24', 60000, ({decodePCM24}) => {
  let sum = 0, output;
  for (let i = 0; i < 60000; i++) {
    output = decodePCM24(pcm, output);
    sum += output[i % 960];
  }
  return sum;
});
