// Adaptive playback on the page. The original receiver remains available
// to browsers that can't create a worker or transfer the Opus module.
const pageCodecs = adaptiveCodecs();

function pcm(data) {
  if (!player) return;
  // Keep the scheduler on the page's clock, including time spent waiting
  // for the main thread to deliver decoded blocks after a UI stall.
  const t = performance.now();
  let packet;
  try {
    packet = ws.worker ? data : pageCodecs.decodePacket(data, codec.value, player);
  } catch {
    return stop('Invalid audio data. Rescan the QR code.');
  }
  if (player.lastSeq === null) setAction('Stop Stream');
  player.receive(packet.seq, packet.flightMs, packet.skipped);
  if (!ws.worker) {
    pageCodecs.acknowledge(ws, player, t);
  } else if (Number.isFinite(packet.decodedAt) && Number.isFinite(performance.timeOrigin)) {
    const handoff = performance.timeOrigin + t - packet.decodedAt;
    player.maxHandoff = Math.max(player.maxHandoff ?? 0, handoff);
  }
  player.push(packet.samples, packet.pcMs, packet.dispatchMs, t, packet.ageMs);
  if (packet.sound) lastSound = t;
  if (t - update > 150) {
    update = t;
    const silent = !lastSound || t - lastSound >= 900;
    showStreamStatus(ctx.state !== 'running' ? 'Starting audio…' :
        player.pending ? 'Buffering…' :
        silent && !mediaPaused ?
            'Connected · ' + computerName + ' is sending silence' : null);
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
    ws?.worker ? 'Web Worker' + (p.maxHandoff == null ? '' :
        ' · Longest wait for page ' + Math.round(p.maxHandoff) + ' ms') : 'Main thread',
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
