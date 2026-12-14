const btn = document.querySelector('#toggle');
const info = document.querySelector('#status');
const computerName = info.dataset.computer || 'your computer';
const playingStatus = 'Playing from ' + computerName;
const settings = document.querySelector('#settings');
const options = document.querySelector('#options');
settings.onclick = () => {
  if (options.showModal) options.showModal();
  else options.setAttribute('open', '');
  options.scrollTop = 0;
};
document.querySelector('#done').onclick = () => {
  if (options.close) options.close();
  else options.removeAttribute('open');
  settings.focus();
};
const transport = document.querySelector('#transport');
const audio = document.querySelector('audio');
let ws, pc, ctx, timer, player;
audio.onplaying = audio.onpause = showRTCStatus;
const resumeAudio = document.querySelector('#resumeAudio');
resumeAudio.onclick = () => ctx?.resume().catch(() => {});
const report = document.querySelector('#report');
const adaptive = () => transport.value !== 'rtc';
const stats = document.querySelector('#stats');
const showStats = document.querySelector('#showStats');
const statsKey = 'anyspeaker.showStats';
try {
  showStats.checked = localStorage.getItem(statsKey) === 'true';
} catch {
  showStats.checked = false;
}
stats.hidden = !showStats.checked;
showStats.onchange = () => {
  stats.hidden = !showStats.checked;
  try {
    localStorage.setItem(statsKey, String(showStats.checked));
  } catch {
    // Private browsing may only allow the setting to last for this page.
  }
};
const guidance = document.querySelector('#guidance');
const normalGuidance = guidance.textContent;

function setAction(label) {
  btn.textContent = label;
  btn.classList.toggle('stop', label === 'Stop');
  presetHint.hidden = label !== 'Play';
}
let warningShown = false;

function showSlowTimers(slow) {
  if (slow === warningShown) return;
  warningShown = slow;
  guidance.classList.toggle('slow', slow);
  guidance.textContent =
      slow ? 'Browser timers are running late. Keep this page in the foreground.' : normalGuidance;
}
let beat, probe, reconnect, disconnectTimer, attempts = 0, bytes = 0;

function scheduleResume(message, delay) {
  info.textContent = message;
  setAction('Cancel');
  reconnect = setTimeout(() => {
    reconnect = null;
    if (document.hidden) return stop('Playback paused. Select Play to restart.');
    play(true)
  }, delay);
}

function lost(socket) {
  if (ws !== socket) return;
  if (pc && attempts >= 2) return fallbackRTC();
  stop('Disconnected. Check the PC window.');
  if (attempts >= 2 || document.hidden) return;
  attempts++;
  scheduleResume('Reconnecting…', 1500 * attempts)
}

const buffer = document.querySelector('#buffer');
const codec = document.querySelector('#codec');
const opus = document.querySelector('#opus');
const rtcNote = document.querySelector('#rtcNote'), rtcGuidance = rtcNote.textContent;
const eq = document.querySelector('#eq'), musicNote = document.querySelector('#musicNote');
const presetHint = document.querySelector('#presetHint');
const modes = [
  {id:'auto', connection:'rtc', codec:'music', buffer:'48',
   hint:'Low delay for everyday listening. Switches automatically if the connection fails.'},
  {id:'video', connection:'adaptive', codec:'music', buffer:'48',
   hint:'Keeps speech in sync with the picture. Late audio may skip.'},
  {id:'music', connection:'adaptive', codec:'flac', buffer:'125',
   hint:'Lossless stereo for music. Works best on a strong Wi-Fi connection.'},
  {id:'smooth', connection:'adaptive', codec:'music', buffer:'190',
   hint:'Fewer dropouts on uneven Wi-Fi, with a little more delay.'}
];

function showPreset() {
  let description = 'Custom playback. Adjust it in Settings or choose a preset above.';
  for (const mode of modes) {
    const matches = transport.value === mode.connection &&
        (adaptive() ? codec.value === mode.codec && buffer.value === mode.buffer :
                      opus.value === 'rtc256');
    document.querySelector('#' + mode.id).checked = matches;
    if (matches) description = mode.hint;
  }
  presetHint.textContent = description;
}

const audioError = 'Audio could not start. Try opening the link directly in your browser.';
function restartPlayback() {
  if (!ws && !reconnect) return;
  stop();
  attempts = 0;
  requestPlaybackSession();
  // Unlock Web Audio in the tap gesture, before waiting for the old stream to close.
  if (adaptive()) {
    try {
      ctx = output();
    } catch {
      return stop(audioError)
    }
  }
  scheduleResume('Switching playback…', 400);
}

for (const mode of modes) {
  const radio = document.querySelector('#' + mode.id);
  radio.disabled = mode.connection === 'rtc' && typeof RTCPeerConnection !== 'function';
  radio.onchange = () => {
    if (radio.disabled || !radio.checked) return;
    transport.value = mode.connection;
    codec.value = mode.codec;
    buffer.value = mode.buffer;
    opus.value = 'rtc256';
    transport.onchange()
  };
}
eq.checked = false;
eq.onchange = restartPlayback;

function videoNote() {
  document.querySelector('#videoNote').hidden = !adaptive() || buffer.value !== '48'
}
function showTransport() {
  musicNote.hidden = true;
  codec.parentElement.hidden = buffer.parentElement.hidden = codec.disabled = buffer.disabled =
      !adaptive();
  rtcNote.textContent = rtcGuidance;
  rtcNote.hidden = adaptive();
  opus.parentElement.hidden = opus.disabled = adaptive();
  videoNote();
  showPreset()
}
transport.onchange = () => {
  showTransport();
  restartPlayback()
};
codec.onchange = opus.onchange = () => {
  musicNote.hidden = true;
  showPreset();
  restartPlayback()
};
buffer.onchange = () => {
  videoNote();
  showPreset();
  restartPlayback()
};
if (typeof RTCPeerConnection !== 'function') transport.value = 'adaptive';
showTransport();

const share = document.querySelector('#share'),
      shareStatus = document.querySelector('#shareStatus');
const summary = document.querySelector('#diagnostics');
let optedIn = false, sharing = null;
share.checked = false;

function sharingStatus() {
  settings.classList.toggle('sharing', optedIn);
  settings.setAttribute('aria-label', optedIn ? 'Settings, diagnostics sharing enabled' : 'Settings');
  summary.textContent = sharing ? 'Playback diagnostics · Sharing' : 'Playback diagnostics';
  shareStatus.textContent = !optedIn ? 'Off · Diagnostics stay on this device' :
      sharing                        ? 'On · Waiting for the first report' :
                                       'On · Sharing starts with playback';
}

function setSharing() {
  sharing = null;
  if (player) player.measure = null;
  if (ws?.readyState === 1) {
    if (optedIn) {
      const now = performance.now();
      sharing = {since: now, last: now, rtt: null, rtc: null};
      if (player) player.beginReport(now);
      ws.send('diag:on');
    } else
      ws.send('diag:off');
  }
  sharingStatus();
}
share.onchange = () => {
  optedIn = share.checked;
  setSharing()
};

function sendReport(now, metrics) {
  if (!sharing || !optedIn || ws?.readyState !== 1 || ws.bufferedAmount > 4096) return;
  const interval_ms = Math.round(now - sharing.last);
  if (interval_ms <= 0) return;
  ws.send('diag:' + JSON.stringify({interval_ms, rtt_ms: sharing.rtt, metrics}));
  sharing.last = now;
  sharing.rtt = null;
}

const canvas = document.querySelector('#spectrum'), paint = canvas.getContext('2d');
const target = new Float32Array(40), bars = new Float32Array(40);
const gradient = paint.createLinearGradient(0, 0, 800, 0);
gradient.addColorStop(0, '#c96832');
gradient.addColorStop(.52, '#f58243');
gradient.addColorStop(1, '#ffb37f');
let drawing = false, lastDraw = 0, received = 0;

function draw(t) {
  if (t - lastDraw < 32) {
    requestAnimationFrame(draw);
    return
  }
  lastDraw = t;
  if (t - received > 300) target.fill(0);
  paint.clearRect(0, 0, 800, 300);
  paint.lineWidth = 10;
  paint.lineCap = 'round';
  paint.strokeStyle = gradient;
  paint.beginPath();
  let moving = false;
  for (let i = 0; i < 40; i++) {
    const diff = target[i] - bars[i];
    bars[i] += diff * (diff > 0 ? .60 : .22);
    if (Math.abs(diff) < .001)
      bars[i] = target[i];
    else
      moving = true;
    const y = .1 + bars[i] * 140, x = i * 20 + 10;
    paint.moveTo(x, 150 - y);
    paint.lineTo(x, 150 + y)
  }
  paint.stroke();
  drawing = moving || t - received < 310;
  if (drawing) requestAnimationFrame(draw)
}

function spectrum(frame) {
  received = performance.now();
  for (let i = 0; i < 40; i++)
    target[i] = frame ? (frame.charCodeAt(i + 4) - 33) / 90 : 0;
  if (!drawing) {
    drawing = true;
    requestAnimationFrame(draw)
  }
}
spectrum(null);

// Request media playback in the user's tap, before WebRTC negotiation or
// Web Audio startup. Avoid changing an already active playback session.
function requestPlaybackSession() {
  try {
    const session = navigator.audioSession;
    if (session && session.type !== 'playback') session.type = 'playback';
  } catch {
    // Browsers can expose the API but reject a change. Keep their default.
  }
}

function output() {
  const Audio = window.AudioContext || window.webkitAudioContext;
  let a;
  try {
    a = new Audio({latencyHint: 'interactive', sampleRate: 48000})
  } catch {
    a = new Audio({latencyHint: 'interactive'})
  }
  a.resume()?.catch(() => {});
  return a
}
document.querySelector('#test').onclick = () => {
  requestPlaybackSession();
  const a = output(), tone = a.createOscillator(), gain = a.createGain();
  gain.gain.value = .075;
  tone.connect(gain).connect(a.destination);
  tone.onended = () => a.close();
  tone.start();
  tone.stop(a.currentTime + .45)
};
let lastSound = 0, update = 0;

function stop(msg = 'Stopped') {
  showSlowTimers(false);
  sharing = null;
  sharingStatus();
  clearInterval(beat);
  clearInterval(probe);
  clearTimeout(disconnectTimer);
  clearTimeout(reconnect);
  reconnect = null;
  stats.textContent = '';
  spectrum(null);
  player = null;
  lastSound = 0;
  clearTimeout(timer);
  if (ws) {
    ws.onopen = ws.onclose = ws.onmessage = null;
    ws.close();
    ws = null
  }
  if (pc) {
    pc.ontrack = pc.onconnectionstatechange = null;
    pc.close();
    pc = null
  }
  if (ctx) {
    ctx.onstatechange = null;
    ctx.close();
    ctx = null
  }
  resumeAudio.hidden = true;
  audio.srcObject = null;
  audio.controls = false;
  setAction('Play');
  info.textContent = msg
}

function selectAdaptive() {
  transport.value = 'adaptive';
  showTransport();
  rtcNote.textContent = 'WebRTC unavailable. Using Adaptive.';
  rtcNote.hidden = false;
}

function fallbackRTC() {
  if (adaptive()) return;
  attempts = 0;
  stop('WebRTC unavailable. Select Play for Adaptive.');
  selectAdaptive();
  // Give the PC a moment to restore its output. The resume prefix also
  // protects a desktop Stop that raced the change of transport.
  if (!document.hidden) scheduleResume('WebRTC unavailable. Switching to Adaptive…', 400);
}

function stoppedByPC(socket) {
  if (ws !== socket) return;
  attempts = 0;
  stop('Stopped on PC. Select Play to restart.');
}
btn.onclick = () => play(false);

function play(resuming) {
  if (!resuming) attempts = 0;
  if (ws || reconnect) {
    attempts = 0;
    return stop()
  }
  requestPlaybackSession();
  report.textContent = 'Measuring…';
  document.querySelector('#outputHint').hidden = true;
  stats.dataset.stream = '';
  setAction('Cancel');
  info.textContent = 'Connecting…';
  let health, socket, lastSync = -Infinity;
  function watchPeer(peer) {
    health = monitorRTC(peer);
    timer = setTimeout(() => {
      if (pc === peer) fallbackRTC()
    }, 8000);
  }
  function resync() {
    if (ws !== socket || socket.readyState !== 1 || performance.now() - lastSync < 60000) return;
    lastSync = performance.now();
    const previous = pc;
    try {
      pc = new RTCPeerConnection({iceServers: []});
      previous.ontrack = previous.onconnectionstatechange = null;
      audio.srcObject = null;
      previous.close();
      clearTimeout(timer);
      clearTimeout(disconnectTimer);
      watchPeer(pc);
      info.textContent = 'Catching up to live audio…';
      socket.send('resync');
    } catch {
      fallbackRTC()
    }
  }
  try {
    if (!adaptive()) {
      // If unavailable, start Web Audio in the original Play gesture.
      try {
        pc = new RTCPeerConnection({iceServers: []})
      } catch {
        selectAdaptive()
      }
    }
    if (adaptive()) {
      ctx ??= output();
      player = new Playout(ctx, Number(buffer.value));
      const local = ctx;
      player.setHidden(document.hidden);
      player.tick(performance.now());
      probe = setInterval(() => {
        if (ctx !== local) return;
        const now = performance.now();
        player.tick(now);
        showSlowTimers(player.slowTimers(now));
        // Flush the final ACK even when a burst ends during the throttle interval.
        acknowledge(now);
      }, 100);
      local.onstatechange = () => {
        if (ctx !== local) return;
        resumeAudio.hidden = local.state === 'running';
        if (local.state === 'interrupted' || local.state === 'suspended') {
          player.pause();
          if (!document.hidden) local.resume().catch(() => {});
        }
      };
      timer = setTimeout(
          () => stop('No audio received. Check the PC window and rescan the latest code.'), 8000)
    } else {
      watchPeer(pc);
    }
    socket = ws = new WebSocket(
        'ws://' + location.host + location.pathname.slice(0, -1) + '-stream', 'anyspeaker-v3');
    socket.binaryType = 'arraybuffer';
    socket.onclose = e => e.code === 4001 ? stoppedByPC(socket) : lost(socket);
    socket.onopen = async () => {
      if (ws !== socket) return;
      if (player && codec.value === 'music') {
        try {
          const decoder = await loadMusic();
          if (ws !== socket || socket.readyState !== 1) return;
          player.music = decoder;
          musicNote.hidden = true;
        } catch {
          if (ws !== socket || socket.readyState !== 1) return;
          codec.value = 'ima';
          showPreset();
          musicNote.hidden = false;
        }
      }
      socket.send(
          (resuming ? 'resume:' : '') + (eq.checked ? 'eq:' : '') +
          (player?.video ? 'video:' : '') + (adaptive() ? codec.value : opus.value));
      if (optedIn) setSharing();
      bytes = 0;
      let since = performance.now(), lastReply = since, pingId = 0;
      const pendingPings = new Map();
      beat = setInterval(() => {
        if (socket !== ws || socket.readyState !== 1) return;
        const now = performance.now();
        if (now - lastReply > 7500) return lost(socket);
        // A throttled background tab may miss the short timer.
        if (player && player.lastSeq !== null) socket.send('ack:' + player.lastSeq);
        if (sharing && player && player.lastSeq !== null && (socket.bufferedAmount || 0) <= 4096) {
          sendReport(now, player.takeReport(now));
        }
        pingId = (pingId + 1) >>> 0;
        pendingPings.set(pingId, now);
        if (pendingPings.size > 5) pendingPings.delete(pendingPings.keys().next().value);
        socket.send('ping:' + pingId);
        const elapsed = now - since;
        since = now;
        const rate = Math.round(bytes * 8 / elapsed);
        bytes = 0;
        if (player) {
          player.maxTimer = Math.max(player.maxTimer, (elapsed - 2000) / 1000);
          stats.dataset.stream = rate + ' kbps · ' + ms(player.queued) + ' queued';
          report.textContent = diagnostics(player)
        } else {
          stats.dataset.stream = 'WebRTC · ' + opus.selectedOptions[0].textContent + ' target';
          rtcStats(pc, health, elapsed, resync)
        }
      }, 2000);
      socket.onmessage = async e => {
        if (ws !== socket) return;
        if (e.data === 'stopped') return stoppedByPC(socket);
        if (e.data === 'ack?') {
          if (player && player.lastSeq !== null && socket.readyState === 1) {
            socket.send('ack:' + player.lastSeq);
            player.acked = player.lastSeq;
            player.ackAt = performance.now();
          }
          return;
        }
        if (typeof e.data === 'string' && e.data.startsWith('viz:')) {
          spectrum(e.data);
          if (pc) return checkQuiet(pc, health, e.data, resync);
          return
        }
        if (e.data === 'diag:saved' || e.data === 'diag:failed') {
          if (sharing)
            shareStatus.textContent = e.data === 'diag:saved' ? 'On · PC saved a report' :
                                                                'On · PC could not save the report';
          return
        }
        if (typeof e.data === 'string' && e.data.startsWith('pong:')) {
          const id = Number(e.data.slice(5)), sent = pendingPings.get(id);
          if (sent === undefined) return;
          pendingPings.delete(id);
          lastReply = performance.now();
          if (player) player.rtt = lastReply - sent;
          if (sharing && sent >= sharing.since) sharing.rtt = Math.round(lastReply - sent);
          stats.textContent = stats.dataset.stream + ' · ' + Math.round(lastReply - sent) +
              (player ? ' ms RTT' : ' ms control RTT') +
              (player ? ' · ' + player.gaps + (player.gaps === 1 ? ' gap' : ' gaps') : '');
          return
        }
        if (typeof e.data !== 'string') {
          attempts = 0;
          bytes += e.data.byteLength;
          clearTimeout(timer);
          return pcm(e.data)
        }
        if (e.data.startsWith('Error')) {
          if (e.data === 'Error: Restoring PC audio.') return lost(socket);
          if (pc && e.data !== 'Error: Another player is connected.') return fallbackRTC();
          return stop(e.data)
        }
        try {
          await answerOffer(pc, e.data, socket)
        } catch {
          if (socket === ws) fallbackRTC()
        }
      }
    };
  } catch {
    if (adaptive())
      stop(audioError);
    else
      fallbackRTC()
  }
};
document.addEventListener('visibilitychange', () => {
  if (pc && audio.srcObject && !audio.paused) requestPlaybackSession();
  player?.setHidden(document.hidden);
  if (!document.hidden && ctx && ctx.state !== 'running') ctx.resume().catch(() => {})
});
window.onpagehide = () => {
  optedIn = share.checked = false;
  stop()
}
