// Both receivers use cumulative acknowledgements. A whole burst can arrive
// in one turn, even on devices that throttle the timer for the final receipt.
function acknowledge(socket, state, now, force = false) {
  const seq = state.lastSeq;
  if (socket.readyState !== 1 || seq === null) return;
  if (!force) {
    if (seq === state.acked) return;
    const pressure = state.video && state.inFlight >= 140 && ((seq - state.acked) >>> 0) >= 3;
    if (!pressure && state.ackAt !== undefined && now - state.ackAt < (state.video ? 40 : 80))
      return;
  }
  socket.send('ack:' + seq);
  state.ackAt = now;
  state.acked = seq;
}

function decodeSamples(data, offset, format, state, seq, skipped) {
  const size = data.byteLength - offset;
  if (size > 0) {
    if (format === 'music') {
      if (skipped || (state.lastSeq !== null && seq !== ((state.lastSeq + 1) >>> 0)))
        state.music.reset();
      return state.music.decode(new Uint8Array(data, offset));
    }
    if (format === 'ima' && size === (state.video ? 512 : 1024))
      return decodeIMA(data, offset);
    if (format === 'pcm' && size % 4 === 0 && size <= 48000 * 4)
      return new Int16Array(data, offset);
    if (format === 'pcm24') {
      state.pcm24 = decodePCM24(new Uint8Array(data, offset), state.pcm24);
      return state.pcm24;
    }
    if (format === 'flac') {
      state.flac ??= new FlacDecoder();
      return state.flac.decode(new Uint8Array(data, offset));
    }
  }
  throw Error('Invalid audio packet');
}

function decodePacket(data, format, state) {
  const header = new DataView(data);
  const seq = header.getUint32(8, true), skipped = header.getUint32(16, true);
  const samples = decodeSamples(data, state.video ? 24 : 20, format, state, seq, skipped);
  let sound = false;
  for (let i = 0; i < samples.length; i++) {
    if (Math.abs(samples[i]) > 12) {
      sound = true;
      break;
    }
  }
  return {
    samples, sound, seq, skipped, byteLength: data.byteLength,
    pcMs: header.getUint32(0, true), dispatchMs: header.getUint32(4, true),
    flightMs: header.getUint32(12, true), ageMs: state.video ? header.getUint32(20, true) : null
  };
}
