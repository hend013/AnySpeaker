// The desktop uses one transport and requires a BUNDLE group even for
// one audio track. Some WebKit builds omit it with the default policy.
function createPeer() {
  return new RTCPeerConnection({iceServers: [], bundlePolicy: 'max-bundle'});
}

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

function rtcTarget(health) {
  return 'WebRTC · Opus · ' + health.bitrate / 1000 + ' kbps target';
}

function tuneBitrate(health, m) {
  const severe = m.loss_ppm >= 50000 || m.jitter_ms >= 60 || m.discarded_packets >= 10;
  const strained = severe || m.loss_ppm >= 10000 || m.jitter_ms >= 20 || m.discarded_packets >= 2;
  const weak = !m.received || severe || m.media_rtt_ms >= 180;
  const fair = strained || m.media_rtt_ms >= 80 || m.lost > 0;
  const detail = !m.received ? 'Waiting for audio' :
      m.loss_ppm != null ? (m.loss_ppm / 10000).toFixed(1) + '% packet loss' :
      m.jitter_ms != null ? m.jitter_ms + ' ms jitter' : 'Receiving audio';
  showQuality(weak ? 'Weak' : fair ? 'Fair' : 'Good', detail);
  // Only Auto gives the PC permission to change the Opus target. An
  // isolated loss is common. Require two bad intervals or a severe one,
  // and restore full quality only after a much longer clean run.
  if (!health.auto || !m.received || m.page_hidden || m.timer_late_ms > 500 ||
      ws?.readyState !== 1) return;
  health.strained = strained ? health.strained + 1 : 0;
  health.clean = fair || weak ? 0 : health.clean + 1;
  const target = severe || health.strained >= 2 ? 128000 : health.clean >= 6 ? 256000 : null;
  if (!target || target === health.bitrate ||
      health.pendingRate && performance.now() - health.sentRateAt < 6000) return;
  health.pendingRate = target;
  health.sentRateAt = performance.now();
  health.strained = health.clean = 0;
  ws.send('bitrate:' + target);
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

// The PC listens on one IPv4 UDP socket. Ignore unrelated interfaces for
// the early-send decision, but leave the browser's original SDP intact.
function udpHostKey(line) {
  const host = /^candidate:\S+ 1 udp \d+ (\S+) (\d{1,5}) typ host(?: [^\r\n]*)?$/i.exec(line);
  if (!host || !Number(host[2]) || Number(host[2]) > 65535) return;
  const address = host[1].toLowerCase().replace(/\.$/, '');
  if (!/^[\w.-]+\.local$/.test(address)) {
    const octets = address.split('.');
    if (octets.length !== 4 || address === '0.0.0.0' ||
        octets.some(part => !/^\d{1,3}$/.test(part) || Number(part) > 255)) return;
  }
  return address + ':' + host[2];
}

let pendingIce;
function cancelIceGathering() {
  pendingIce?.(false);
}

// Exchange one answer. Some browsers deliver candidates as events before
// they appear in localDescription, including during setLocalDescription.
async function gatherAnswer(peer, sdp) {
  const hosts = new Map();
  const ufrag = /^a=ice-ufrag:(\S+)/m.exec(sdp)?.[1];
  const mid = /^a=mid:(\S+)/m.exec(sdp)?.[1];
  let timeout, grace, resolve;
  const gathered = new Promise(done => { resolve = done });
  function finish(send = true) {
    if (pendingIce !== finish) return;
    pendingIce = null;
    peer.onicecandidate = peer.onicegatheringstatechange = null;
    clearTimeout(timeout);
    clearTimeout(grace);
    resolve(send);
  }
  function ready() {
    // Allow other interfaces to contribute without waiting for slow ones.
    grace ??= setTimeout(() => finish(), 75);
  }
  cancelIceGathering();
  pendingIce = finish;
  peer.onicecandidate = ({candidate}) => {
    if (pendingIce !== finish) return;
    if (!candidate) return finish();
    const line = candidate.candidate;
    const key = udpHostKey(line);
    if (!key || candidate.sdpMLineIndex > 0 ||
        (mid && candidate.sdpMid != null && candidate.sdpMid !== mid)) return;
    const generation = candidate.usernameFragment || /\bufrag (\S+)/.exec(line)?.[1];
    if (ufrag && generation && generation !== ufrag) return;
    if (!hosts.has(key)) hosts.set(key, 'a=' + line);
    ready();
  };
  peer.onicegatheringstatechange = () => {
    if (peer.iceGatheringState === 'complete') finish();
  };
  try {
    await peer.setLocalDescription({type: 'answer', sdp});
    if (pendingIce === finish) {
      if (peer.iceGatheringState === 'complete') finish();
      else {
        timeout = setTimeout(() => finish(), 1000);
        if (peer.localDescription.sdp.split(/\r?\n/).some(line => udpHostKey(line.slice(2)))) ready();
      }
    }
    if (!await gathered) return;
    const local = peer.localDescription.sdp;
    if (!hosts.size) return local;
    const lines = local.trimEnd().split(/\r?\n/);
    for (const line of lines) hosts.delete(udpHostKey(line.slice(2)));
    if (!hosts.size) return local;
    // AnySpeaker negotiates exactly one audio section.
    const end = lines.indexOf('a=end-of-candidates');
    lines.splice(end < 0 ? lines.length : end, 0, ...hosts.values());
    return lines.join('\r\n') + '\r\n';
  } finally {
    finish(false);
  }
}

// Only retain the negotiation stage. Addresses and SDP stay out of
// the on-screen status and playback reports.
function setupTimeout(peer, health) {
  if (!health.offer) return {detail: 'WebRTC timed out waiting for the PC offer'};
  if (!health.answered) return {detail: 'WebRTC timed out preparing the browser reply'};
  if (['connected', 'completed'].includes(peer.iceConnectionState))
    return {detail: 'WebRTC timed out securing the audio connection'};
  return {
    network: true,
    detail: health.udpHost ? 'WebRTC timed out checking the network path' :
                             'WebRTC timed out. The browser shared no local UDP address'
  };
}

async function answerOffer(peer, offer, socket, health) {
  health.offer = true;
  const current = () => peer === pc && socket === ws && socket.readyState === 1;
  try {
    await peer.setRemoteDescription({type: 'offer', sdp: offer});
    if (!current()) return;
    const answer = await peer.createAnswer();
    if (!current()) return;
    // Configure the local decoder for stereo as well as the copy sent to the PC.
    const sdp = await gatherAnswer(peer, stereoAnswer(answer.sdp));
    if (sdp && current()) {
      socket.send(sdp);
      health.answered = true;
      health.udpHost = sdp.split(/\r?\n/).some(line => udpHostKey(line.slice(2)));
    }
  } catch (error) {
    // Resync can replace the peer without replacing the signalling socket.
    if (current()) throw error;
  }
}

function recoverRTC(peer) {
  if (peer !== pc) return;
  lost(ws);
}

function waitingForAudio() {
  return trackPrompt || pc?.connectionState !== 'connected' ||
      (audio.srcObject && audio.readyState < 2);
}

function showRTCStatus() {
  if (waitingForAudio()) return;
  if (audio.srcObject && !audio.paused) closeOutput();
  const message = streamStatus();
  if (info.textContent !== message) info.textContent = message;
}

function monitorRTC(peer) {
  const health = {
    auto: opus.value === 'rtc256',
    bitrate: opus.value === 'rtc' ? 128000 : opus.value === 'rtc320' ? 320000 : 256000,
    clean: 0,
    strained: 0,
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
    e.track.onended = () => {
      if (health.track === e.track) recoverRTC(peer);
    };
    if (trackPrompt) finishTrackPrompt();
    // srcObject takes priority over the silent clip. Clearing src first
    // would interrupt the playback session unlocked by the original tap.
    audio.srcObject = new MediaStream([e.track]);
    playTrack(peer);
  };
  peer.onconnectionstatechange = () => {
    if (peer !== pc) return;
    if (peer.connectionState === 'connected') {
      if (!trackPrompt) setAction('Stop Stream');
      clearTimeout(disconnectTimer);
      clearTimeout(timer);
      health.progressAt = performance.now();
      showRTCStatus();
    } else if (peer.connectionState === 'failed') {
      if (health.progressAt === null)
        fallbackRTC(true, 'WebRTC could not connect', {network: true});
      else
        recoverRTC(peer);
    } else if (peer.connectionState === 'disconnected' && health.progressAt !== null) {
      clearTimeout(disconnectTimer);
      if (!trackPrompt) info.textContent = 'WebRTC interrupted…';
      disconnectTimer = setTimeout(() => {
        if (peer.connectionState !== 'connected') recoverRTC(peer)
      }, 4000);
    }
  };
  return health;
}

async function rtcStats(peer, health, elapsed, resync) {
  if (trackPrompt || peer?.connectionState !== 'connected') return;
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
        closeOutput();
        health.progressAt = now;
        if (++health.good >= 2) attempts = 0;
      }
      health.packets = r.packetsReceived;
      report.textContent = rtcTarget(health) + (health.auto ? ' · Auto' : '') + '\n' +
          rtcReport(r, metrics);
      if (interval) {
        tuneBuffer(health, metrics);
        tuneBitrate(health, metrics);
      }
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
