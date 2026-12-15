// Adaptive packets use a 20-byte header plus capture age in Video sync.
const headerSize = 20;

function acknowledge(now) {
  if (ws?.readyState !== 1 || player.lastSeq === null || player.lastSeq === player.acked) return;
  // A whole burst may arrive in one callback turn. Send cumulative receipts
  // under pressure even if iOS throttles the timer that flushes the final ACK.
  const pressure =
      player.video && player.inFlight >= 140 && ((player.lastSeq - player.acked) >>> 0) >= 3;
  if (!pressure && player.ackAt !== undefined && now - player.ackAt < (player.video ? 40 : 80))
    return;
  ws.send('ack:' + player.lastSeq);
  player.ackAt = now;
  player.acked = player.lastSeq;
}
const flacDecoder = new FlacDecoder();

function decodeAudioPacket(data) {
  const offset = player.video ? 24 : headerSize;
  const size = data.byteLength - offset;
  if (size > 0) {
    if (codec.value === 'music') {
      const h = new DataView(data);
      if (h.getUint32(16, true) ||
          (player.lastSeq !== null && h.getUint32(8, true) !== ((player.lastSeq + 1) >>> 0)))
        player.music.reset();
      return player.music.decode(new Uint8Array(data, offset));
    }
    if (codec.value === 'ima' && size === (player.video ? 512 : 1024))
      return decodeIMA(data, offset);
    if (codec.value === 'pcm' && size % 4 === 0 && size <= 48000 * 4)
      return new Int16Array(data, offset);
    if (codec.value === 'pcm24') return decodePCM24(new Uint8Array(data, offset));
    if (codec.value === 'flac') return flacDecoder.decode(new Uint8Array(data, offset));
  }
  throw Error('Invalid audio packet')
}

function pcm(data) {
  if (!player) return;
  const t = performance.now();
  let input;
  try {
    input = decodeAudioPacket(data)
  } catch {
    return stop('Invalid audio data. Rescan the QR code.')
  }
  const header = new DataView(data);
  const seq = header.getUint32(8, true);
  if (player.lastSeq === null) setAction('Stop Stream');
  player.receive(seq, header.getUint32(12, true), header.getUint32(16, true));
  acknowledge(t);
  player.push(
      input, header.getUint32(0, true), header.getUint32(4, true), t,
      player.video ? header.getUint32(20, true) : null);
  for (let i = 0; i < input.length; i++) {
    if (Math.abs(input[i]) > 12) {
      lastSound = t;
      break
    }
  }
  if (t - update > 150) {
    update = t;
    const msg = ctx.state !== 'running'  ? 'Starting audio…' :
        player.pending                   ? 'Buffering…' :
        mediaPaused || !gainPercent || !masterPercent || (lastSound && t - lastSound < 900) ? streamStatus() :
        'Connected · ' + computerName + ' is sending silence';
    if (info.textContent !== msg) info.textContent = msg
  }
}

function ms(seconds) {
  return Math.round(1000 * seconds) + ' ms'
}

function adaptiveQuality(p) {
  const gaps = p.gaps - (p.lastGaps || 0);
  const skipped = p.skipped > (p.lastSkipped || 0);
  const lost = p.lastSeq === null || p.lastSeq === p.lastQualitySeq;
  p.lastGaps = p.gaps;
  p.lastSkipped = p.skipped;
  p.lastQualitySeq = p.lastSeq;
  const weak = lost || gaps > 0 || skipped || p.rtt >= 180;
  const fair = p.rtt >= 80 || p.recentJitter >= .05;
  p.recentJitter = 0;
  showQuality(weak ? 'Weak' : fair ? 'Fair' : 'Good',
      lost ? 'Waiting for audio' : gaps ? 'Audio interrupted' : skipped ? 'PC skipped audio' :
      p.rtt != null ? Math.round(p.rtt) + ' ms round trip' : 'Receiving audio');
}

function gapHint(e) {
  // These symptoms overlap. Describe the strongest timing clue, without
  // inferring the condition of the Wi-Fi from a single delayed callback.
  if (e.capture >= e.scheduled && e.capture >= .05) return 'Long interval at PC capture';
  if (e.dispatchMs >= Math.max(30, e.scheduled * 1000)) return 'Delayed PC dispatch';
  if (e.slow || e.timerMs >= Math.max(50, e.scheduled * 500))
    return e.hidden ? 'Late browser timer while hidden' : 'Late browser timer';
  if (e.arrival > e.capture + .025) return 'Delayed delivery to browser';
  return 'Low scheduled audio reserve';
}

function diagnostics(p) {
  return [
    'Target ' + ms(p.target) + ' · Queued ' + ms(p.queued),
    ...(p.sync ? [
      p.anchor ? 'Clock sample RTT ' + Math.round(p.anchor.rtt) + ' ms · Adjustment ' + p.trimMs +
          ' ms' : 'Waiting for the PC clock',
      p.skewMs == null ? 'Waiting for synced audio' :
          'Estimated scheduling error ' + p.skewMs.toFixed(1) + ' ms'
    ] : []),
    ...(p.video ?
            ['Estimated PC to Web Audio ' +
             (p.renderMs != null && p.rtt != null ? Math.round(p.renderMs + p.rtt / 2) + ' ms' :
                                                    'unavailable')] :
            []),
    'Unacknowledged audio ' + p.inFlight + ' ms · Peak ' + p.maxFlight + ' ms',
    'Skipped by PC ' + ms(p.skipped / 48000), 'Longest interval between audio packets',
    'PC capture ' + ms(p.maxSender) + ' · Browser ' + ms(p.maxArrival),
    'Longest PC dispatch delay ' + p.maxDispatch + ' ms',
    'Longest browser timer delay ' + ms(p.maxTimer),
    'Page ' + (p.hidden ? 'hidden' : 'visible') + ' · Timers ' +
        (p.slowTimers(performance.now()) ? 'running late' : 'normal'),
    'Audio interruptions ' + p.waits + ' · Queue resets ' + p.resets,
    'Underruns ' + p.gaps + ' · Empty time ' + ms(p.gapTime),
    'Stale audio removed ' + ms(p.discarded / 48000),
    'Clock adjustment ' + ((p.ratio - 1) * 100).toFixed(2) + '%',
    ...(p.events.length ?
            [
              '\nRecent underruns',
              ...p.events.map(
                  e => '#' + e.id + ' at ' + e.at.toFixed(1) + ' s · ' + e.state +
                      ' · ' + gapHint(e) + '\nPrior queue ' + ms(e.queue) + '\nPC capture ' + ms(e.capture) +
                      ' · Dispatch ' + e.dispatchMs + ' ms' +
                      '\nBrowser ' + ms(e.arrival) + ' · Timer delay ' + Math.round(e.timerMs) +
                      ' ms' +
                      '\nScheduled ' + ms(e.scheduled) + ' · ' + (e.hidden ? 'Hidden' : 'Visible') +
                      ' · Timer ticks ' + e.ticks)
            ] :
            [])
  ].join('\n')
}
