// Feed the native portable encoder output to the same JS and WASM as a phone.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const load = name => fs.readFileSync(path.join(__dirname, '..', name));
const page = load('src/player.html').toString();
const ima = page.slice(page.indexOf('const steps='), page.indexOf('function acknowledge('));
const {decodeIMA, decodePCM24, FlacDecoder, MusicDecoder} = Function(
  [ima, load('src/lossless.js'), load('src/music.js'),
   'return {decodeIMA, decodePCM24, FlacDecoder, MusicDecoder}'].join('\n'))();
const flac = new FlacDecoder();
const music = new MusicDecoder(new WebAssembly.Module(load('assets/opus.wasm')));
let count = 0;
for (const line of fs.readFileSync(0, 'utf8').trim().split('\n')) {
  const [mode, block, expected, binary] = JSON.parse(line);
  const bytes = Uint8Array.from(binary);
  const decoded = {
    pcm: () => new Int16Array(bytes.buffer),
    pcm24: () => decodePCM24(bytes),
    ima: () => decodeIMA(bytes.buffer, 0),
    music: () => music.decode(bytes),
    flac: () => flac.decode(bytes),
  }[mode]();
  assert.equal(decoded.length, expected.length);
  if (mode === 'flac' || mode === 'pcm') assert.deepEqual(Array.from(decoded), expected);
  if (mode === 'pcm24') assert.ok(decoded.every((sample,i) => Math.abs(sample-expected[i]) <= 0.51));
  if (block > 1) {
    for (const [c,hz] of [440,1200].entries()) {
      const amplitude = f => {
        let re=0, im=0;
        for(let i=0; i<decoded.length/2; i++) {
          const a=2*Math.PI*f*i/48000;
          re+=decoded[i*2+c]*Math.cos(a);
          im+=decoded[i*2+c]*Math.sin(a);
        }
        return 4*Math.hypot(re,im)/decoded.length;
      };
      assert.ok(amplitude(hz)>8000 && amplitude(hz)>4*amplitude(1640-hz),mode+' stereo channel '+c);
    }
  }
  count++;
}
assert.equal(count,96);
