// This app negotiates one send-only Opus stream. Preserve the browser's
// payload type, ICE credentials and any unrelated format parameters.
function stereoAnswer(sdp) {
  const pt = /^a=rtpmap:(\d+) opus\/48000\/2\s*$/im.exec(sdp)?.[1];
  if (!pt) return sdp;
  const fmt = new RegExp('^a=fmtp:' + pt + ' ([^\\r\\n]*)', 'im');
  if (!fmt.test(sdp)) {
    return sdp.replace(
        new RegExp('^a=rtpmap:' + pt + ' [^\\r\\n]*', 'im'), '$&\r\na=fmtp:' + pt + ' stereo=1')
  }
  return sdp.replace(fmt, (_, params) => {
    const rest = params.split(';').filter(p => p.trim() && !/^\s*stereo\s*=/i.test(p));
    return 'a=fmtp:' + pt + ' ' + [...rest, 'stereo=1'].join(';')
  });
}

const rtcFrameMs = 10;

function requestBuffer(health, ms) {
  const receiver = health.receiver;
  try {
    if (receiver && 'jitterBufferTarget' in receiver) {
      receiver.jitterBufferTarget = ms;
      health.requested = ms;
      return
    }
  } catch {
  }
  // Unsupported or rejected. Leave playback under browser control.
  health.requested = null;
}

function tuneBuffer(health, m) {
  if (health.requested == null || !m.received) return;
  const current = health.requested;
  // The request is a hint. Avoid adding a second safety margin when the
  // receiver is already targeting at least one more frame on its own.
  const next = Math.min(40, current + rtcFrameMs);
  const covered =
      (m.minimum_buffer_ms ?? 0) >= next || (m.target_buffer_ms ?? 0) >= current + rtcFrameMs;
  const concealed = (m.concealed ?? 0) - (m.silent_concealed ?? 0);
  const unstable = m.lost > 0 || m.discarded_packets > 0 || concealed >= 480 ||
      m.jitter_ms > Math.max(10, current);
  if (unstable && !covered) {
    health.stable = 0;
    if (current < next) requestBuffer(health, next);
  } else if (current > rtcFrameMs && ++health.stable >= 2) {
    health.stable = 0;
    requestBuffer(health, current - rtcFrameMs);
  }
}
// A receiver can raise its own target above a second after an outage. A
// backlog that large is audible even when it matches the browser's target.
const lateAudioMs = 250;

function needsResync(health, m) {
  const behind = m?.received > 0 && m.buffer_ms >= lateAudioMs;
  health.backlog = behind ? (health.backlog || 0) + 1 : 0;
  return behind && (m.buffer_ms >= 500 || health.backlog >= 2 || health.quiet) && !m.page_hidden &&
      (m.media_rtt_ms == null || m.media_rtt_ms < 100) && (m.jitter_ms == null || m.jitter_ms < 20);
}
// The existing visualiser goes flat shortly after desktop audio stops.
// Silence alone never cuts off sound. Check the actual delay once per
// transition without moving the two-second reporting baseline.
const quietSpectrum = 'viz:' + '!'.repeat(40);

function checkQuiet(peer, health, frame, resync) {
  const wasQuiet = health.quiet;
  health.quiet = frame === quietSpectrum;
  if (!health.quiet || wasQuiet !== false || document.hidden || audio.paused ||
      peer.connectionState !== 'connected' || !peer.getStats || health.checkingQuiet)
    return;
  const last = health.previous, now = performance.now();
  if (!last || now - (health.lastCheck ?? -Infinity) < 750) return;
  health.lastCheck = now;
  return measureQuietDelay(peer, health, last, now, resync);
}

async function measureQuietDelay(peer, health, last, now, resync) {
  health.checkingQuiet = true;
  try {
    const data = await peer.getStats();
    if (peer !== pc || peer.connectionState !== 'connected' || !health.quiet || audio.paused ||
        document.hidden || performance.now() - now > 500)
      return;
    const r = data.get(last.r.id);
    if (!r) return;
    const interval = rtcInterval(r, last.r, performance.now() - last.now);
    if (interval?.received > 0 && interval.buffer_ms >= lateAudioMs) resync();
  } catch {
    // Missing receiver statistics leave the regular playback checks in charge.
  } finally {
    health.checkingQuiet = false
  }
}

function rtcPath(data) {
  let selected, backup;
  data.forEach(r => {
    if (r.type === 'transport' && r.selectedCandidatePairId)
      selected = data.get?.(r.selectedCandidatePairId);
    if (r.type === 'candidate-pair' && r.state === 'succeeded' && r.nominated) backup = r;
  });
  const pair = selected || backup;
  const protocol = pair && data.get?.(pair.localCandidateId)?.protocol;
  return {
    media_rtt_ms: rtcMs(pair?.currentRoundTripTime),
    protocol: protocol === 'udp' || protocol === 'tcp' ? protocol : null
  };
}

function rtcMs(seconds) {
  return Number.isFinite(seconds) && seconds >= 0 ? Math.round(seconds * 1000) : null
}
// All receive counters are cumulative. The same interval drives the phone
// readout and buffer hints whether or not the user shares measurements.

function rtcInterval(r, prev, elapsed) {
  if (!prev || prev.id !== r.id || r.packetsReceived < prev.packetsReceived || elapsed <= 0)
    return null;
  const delta = key =>
      Number.isFinite(r[key]) && Number.isFinite(prev[key]) && r[key] >= prev[key] ?
      r[key] - prev[key] :
      null;
  const received = delta('packetsReceived');
  const lost = Number.isFinite(r.packetsLost) && Number.isFinite(prev.packetsLost) ?
      r.packetsLost - prev.packetsLost :
      null;  // Late packets can reduce the loss count.
  const missing = Math.max(0, lost);
  const emitted = delta('jitterBufferEmittedCount');
  const average = key => emitted > 0 && delta(key) != null ? rtcMs(delta(key) / emitted) : null;
  const bytes = delta('bytesReceived');
  return {
    received,
    lost,
    loss_ppm: lost != null && received + missing > 0 ?
        Math.round(1e6 * missing / (received + missing)) :
        null,
    kbps: bytes == null ? null : Math.round(bytes * 8 / elapsed),
    concealed: delta('concealedSamples'),
    silent_concealed: delta('silentConcealedSamples'),
    discarded_packets: delta('packetsDiscarded'),
    concealment_events: delta('concealmentEvents'),
    buffer_ms: average('jitterBufferDelay'),
    minimum_buffer_ms: average('jitterBufferMinimumDelay'),
    target_buffer_ms: average('jitterBufferTargetDelay')
  };
}

function rtcReport(r, m) {
  const show = (v, unit = '') => v == null ? 'unavailable' : v + unit;
  return [
    'Received ' + r.packetsReceived + ' packets · Lost ' + show(r.packetsLost),
    'Recent loss ' + (m.loss_ppm == null ? 'unavailable' : (m.loss_ppm / 10000).toFixed(2) + '%') +
        ' · Audio ' + show(m.kbps, ' kbps'),
    'Media RTT ' + show(m.media_rtt_ms, ' ms') +
        (m.protocol ? ' (' + m.protocol.toUpperCase() + ')' : '') + ' · Jitter ' +
        show(m.jitter_ms, ' ms'),
    'Buffer delay ' + show(m.buffer_ms, ' ms') + ' · Browser target ' +
        show(m.target_buffer_ms, ' ms'),
    'Minimum ' + show(m.minimum_buffer_ms, ' ms') + ' · Requested ' +
        (m.requested_buffer_ms == null ? 'browser managed' : m.requested_buffer_ms + ' ms'),
    'Recent concealed samples ' + show(m.concealed) + ' · Events ' + show(m.concealment_events),
    'Discarded packets ' + show(m.discarded_packets) + ' · Timer delay ' +
        show(m.timer_late_ms, ' ms')
  ].join('\n');
}

async function answerOffer(peer, offer, socket) {
  await peer.setRemoteDescription({type: 'offer', sdp: offer});
  if (socket !== ws) return;
  const answer = await peer.createAnswer();
  if (socket !== ws) return;
  // The browser configures its decoder from the local answer. Changing only
  // the copy sent to the PC left both output channels playing identical mono.
  await peer.setLocalDescription({type: 'answer', sdp: stereoAnswer(answer.sdp)});
  if (socket !== ws) return;
  // The server exchanges complete descriptions, not trickled candidates.
  if (peer.iceGatheringState !== 'complete') {
    await new Promise(resolve => {
      const done = () => {
        clearTimeout(timeout);
        peer.removeEventListener('icegatheringstatechange', change);
        resolve()
      };
      const change = () => {
        if (peer.iceGatheringState === 'complete') done()
      };
      const timeout = setTimeout(done, 1800);
      peer.addEventListener('icegatheringstatechange', change);
      change()
    })
  }
  if (socket === ws && peer === pc) socket.send(peer.localDescription.sdp)
}

function recoverRTC(peer) {
  if (peer !== pc) return;
  lost(ws);
}

function showRTCStatus() {
  if (pc?.connectionState !== 'connected') return;
  info.textContent = audio.controls && audio.paused ? 'Use the audio control to play' : playingStatus;
}

function monitorRTC(peer) {
  const health = {
    packets: 0,
    progressAt: null,
    good: 0,
    busy: false,
    track: null,
    stable: 0,
    requested: null,
    previous: null
  };
  peer.ontrack = e => {
    if (peer !== pc) return;
    health.track = e.track;
    health.receiver = e.receiver;
    requestBuffer(health, rtcFrameMs);
    e.track.onended = () => recoverRTC(peer);
    audio.srcObject = new MediaStream([e.track]);
    // A replacement track can arrive without a new Play gesture.
    requestPlaybackSession();
    audio.play().catch(() => {
      if (peer === pc) {
        audio.controls = true;
        showRTCStatus()
      }
    });
  };
  peer.onconnectionstatechange = () => {
    if (peer !== pc) return;
    if (peer.connectionState === 'connected') {
      setAction('Stop');
      clearTimeout(disconnectTimer);
      clearTimeout(timer);
      health.progressAt = performance.now();
      showRTCStatus();
    } else if (peer.connectionState === 'failed') {
      if (health.progressAt === null)
        fallbackRTC();
      else
        recoverRTC(peer);
    } else if (peer.connectionState === 'disconnected') {
      clearTimeout(disconnectTimer);
      info.textContent = 'WebRTC interrupted…';
      disconnectTimer = setTimeout(() => {
        if (peer.connectionState !== 'connected') recoverRTC(peer)
      }, 4000);
    }
  };
  return health;
}

async function rtcStats(peer, health, elapsed, resync) {
  if (peer?.connectionState !== 'connected') return;
  const stalled = () => health.packets ? recoverRTC(peer) : fallbackRTC();
  const checkMuted = () => {
    if ((!health.track || health.track.muted) && performance.now() - health.progressAt >= 6000)
      stalled();
  };
  if (!peer.getStats || health.busy) {
    if (!peer.getStats) report.textContent = 'Receiver statistics unavailable';
    checkMuted();
    return;
  }
  health.busy = true;
  try {
    const consent = sharing;
    const data = await peer.getStats();
    if (peer !== pc || peer.connectionState !== 'connected') return;
    const now = performance.now();
    let hasCounter = false, behind = false;
    data.forEach(r => {
      if (r.type !== 'inbound-rtp' || (r.kind !== 'audio' && r.mediaType !== 'audio')) return;
      if (!Number.isFinite(r.packetsReceived)) return;
      hasCounter = true;
      const last = health.previous;
      const interval = rtcInterval(r, last?.r, now - last?.now);
      const metrics = {
        kind: 'webrtc',
        ...interval,
        ...rtcPath(data),
        jitter_ms: rtcMs(r.jitter),
        page_hidden: document.hidden,
        timer_late_ms: Math.max(0, Math.round(elapsed - 2000)),
        requested_buffer_ms: health.requested
      };
      health.previous = {r, now};
      // An interval can be uploaded only if both samples were collected
      // during this opt-in, including when getStats() resolved late.
      if (sharing && sharing === consent) {
        if (interval && sharing.rtc === last)
          sendReport(now, metrics);
        else
          sharing.last = now;
        sharing.rtc = health.previous;
      }
      if (r.packetsReceived > health.packets) {
        health.progressAt = now;
        if (++health.good >= 2) attempts = 0;
      }
      health.packets = r.packetsReceived;
      report.textContent = rtcReport(r, metrics);
      if (interval) tuneBuffer(health, metrics);
      behind = needsResync(health, metrics);
    });
    if (behind && peer === pc && !audio.paused) return resync();
    if (!hasCounter) health.backlog = 0;
    // A working signalling socket does not guarantee that RTP is flowing.
    if (!hasCounter && health.track && !health.track.muted && health.packets === 0) {
      report.textContent = 'Receiver statistics unavailable';
      health.progressAt = now;
    }
    if (health.progressAt !== null && now - health.progressAt >= 6000) stalled();
  } catch {
    if (peer === pc) {
      report.textContent = 'Receiver statistics unavailable';
      checkMuted();
    }
  } finally {
    health.busy = false
  }
}
