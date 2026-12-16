// IMA WAV blocks contain independent stereo predictors followed by groups of 8 samples per channel.
const steps = [
  7,     8,     9,     10,    11,    12,    13,    14,    16,    17,    19,   21,    23,
  25,    28,    31,    34,    37,    41,    45,    50,    55,    60,    66,   73,    80,
  88,    97,    107,   118,   130,   143,   157,   173,   190,   209,   230,  253,   279,
  307,   337,   371,   408,   449,   494,   544,   598,   658,   724,   796,  876,   963,
  1060,  1166,  1282,  1411,  1552,  1707,  1878,  2066,  2272,  2499,  2749, 3024,  3327,
  3660,  4026,  4428,  4871,  5358,  5894,  6484,  7132,  7845,  8630,  9493, 10442, 11487,
  12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767
];
const adjust = [-1, -1, -1, -1, 2, 4, 6, 8];
const decoded = new Int16Array(1017 * 2), shortDecoded = new Int16Array(505 * 2);

// Each step index has eight magnitudes and two signs. Build these once on
// first use. The largest difference exceeds the signed 16-bit range.
let imaDeltas;
function buildImaDeltas() {
  const table = new Int32Array(steps.length * 16);
  for (let i = 0; i < steps.length; i++) {
    const step = steps[i];
    for (let code = 0; code < 8; code++) {
      const diff = (step >> 3) + ((code & 1) ? step >> 2 : 0) + ((code & 2) ? step >> 1 : 0) +
          ((code & 4) ? step : 0);
      table[i * 16 + code] = diff;
      table[i * 16 + code + 8] = -diff;
    }
  }
  return table;
}

function decodeIMA(data, offset) {
  const deltas = imaDeltas ??= buildImaDeltas();
  // Playout copies this block into the ring before the next packet arrives.
  const bytes = new DataView(data, offset), out = bytes.byteLength === 512 ? shortDecoded : decoded;
  for (let ch = 0; ch < 2; ch++) {
    let sample = bytes.getInt16(ch * 4, true), idx = bytes.getUint8(ch * 4 + 2), pos = ch;
    if (idx >= steps.length) throw Error('Invalid IMA step index');
    out[pos] = sample;
    for (let i = 8 + 4 * ch; i < bytes.byteLength; i += 8) {
      const group = bytes.getUint32(i, true);
      for (let k = 0; k < 8; k++) {
        const code = (group >>> (4 * k)) & 15;
        sample = Math.max(-32768, Math.min(32767, sample + deltas[idx * 16 + code]));
        idx = Math.max(0, Math.min(88, idx + adjust[code & 7]));
        pos += 2;
        out[pos] = sample;
      }
    }
  }
  return out
}
