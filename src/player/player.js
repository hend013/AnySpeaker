const btn = document.querySelector('#toggle');
const info = document.querySelector('#status');
const computerName = info.dataset.computer || 'your computer';
const playingStatus = 'Playing from ' + computerName;
const settings = document.querySelector('#settings');
const options = document.querySelector('#options');
settings.onclick = () => {
  document.querySelector('#settingsName').append(nameRow);
  if (options.showModal) options.showModal();
  else options.setAttribute('open', '');
  options.scrollTop = 0;
};
options.onclose = () => {
  saveDeviceName();
  nameHome.append(nameRow);
};
document.querySelector('#done').onclick = () => {
  if (options.close) options.close();
  else {
    options.removeAttribute('open');
    options.onclose();
  }
  settings.focus();
};
const transport = document.querySelector('#transport');
const audio = document.querySelector('audio');
let ws, pc, ctx, timer, player, previousOutput;
audio.onplaying = () => {
  if (!audio.srcObject || !pc) return;
  if (trackPrompt && !audio.paused) return finishTrackPrompt();
  showRTCStatus();
};
audio.onpause = () => {
  if (pc && audio.srcObject && audio.paused && !document.hidden) playTrack(pc);
};
const report = document.querySelector('#report');
const adaptive = () => transport.value !== 'rtc';
const stats = document.querySelector('#stats');
const quality = document.querySelector('#quality');
function preference(name, display) {
  const toggle = document.querySelector('#' + name);
  const key = 'anyspeaker.' + name;
  try {
    toggle.checked = localStorage.getItem(key) === 'true';
  } catch {
    toggle.checked = false;
  }
  if (display) display.hidden = !toggle.checked;
  toggle.onchange = () => {
    if (display) display.hidden = !toggle.checked;
    try {
      localStorage.setItem(key, String(toggle.checked));
    } catch {
      // Private browsing may only allow the setting to last for this page.
    }
  };
  return toggle;
}
preference('showStats', stats);
preference('showQuality', quality);
const lowPower = preference('lowPower');

function showQuality(grade, detail) {
  const line = grade + ' connection · ' + detail;
  if (quality.textContent === line) return;
  quality.dataset.grade = grade;
  quality.textContent = line;
}
const guidance = document.querySelector('#guidance');
const normalGuidance = guidance.textContent;

function setAction(label) {
  btn.textContent = label;
  btn.classList.toggle('stop', label === 'Stop Stream');
  presetHint.hidden = label !== 'Play';
  nameHome.hidden = label !== 'Play';
  if (label === 'Stop Stream') connectControls(ws);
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

function scheduleResume(message, delay, handoffRetries = 0) {
  info.textContent = message;
  setAction('Cancel');
  reconnect = setTimeout(() => {
    reconnect = null;
    if (document.hidden) return stop('Playback paused. Select Play to restart.');
    play(true, handoffRetries)
  }, delay);
}

function lost(socket) {
  if (ws !== socket) return;
  if (ticket && navigator.onLine === false) return pairingInterrupted();
  if (pc && attempts >= 2) return fallbackRTC();
  if (attempts >= 2 || document.hidden) return stop('Disconnected. Check the PC window.');
  stop(undefined, true);
  attempts++;
  scheduleResume('Reconnecting…', attempts === 1 ? 400 : 1500, 2)
}

const buffer = document.querySelector('#buffer');
const codec = document.querySelector('#codec');
const opus = document.querySelector('#opus');
const syncDevices = document.querySelector('#syncDevices');
const trim = document.querySelector('#trim');
syncDevices.checked = false;
// Browsers can restore a select independently of its controlling switch.
if (buffer.value === '250') buffer.value = '125';
let previousSettings;
syncDevices.onchange = () => {
  if (syncDevices.checked) {
    previousSettings = [transport.value, codec.value, buffer.value];
    transport.value = 'adaptive';
    codec.value = 'pcm';
    buffer.value = '250';
  } else {
    [transport.value, codec.value, buffer.value] = previousSettings;
  }
  transport.onchange();
};
trim.onchange = restartPlayback;
const rtcNote = document.querySelector('#rtcNote'), rtcGuidance = rtcNote.textContent;
const fallback = document.querySelector('#fallback');
const eq = document.querySelector('#eq'), musicNote = document.querySelector('#musicNote');
const presetHint = document.querySelector('#presetHint');
const modes = [
  {id:'auto', connection:'rtc', codec:'music', buffer:'48',
   hint:'Tries another connection if playback fails.'},
  {id:'video', connection:'adaptive', codec:'music', buffer:'48',
   hint:'Skips late audio to keep up with the picture.'},
  {id:'music', connection:'adaptive', codec:'flac', buffer:'125',
   hint:'Works best with a strong Wi-Fi signal.'},
  {id:'smooth', connection:'adaptive', codec:'music', buffer:'190',
   hint:'Adds a little delay to handle uneven Wi-Fi.'}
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
  presetHint.textContent = syncDevices.checked ? 'Sync devices · 250 ms delay' : description;
}

const audioError = 'Audio could not start. Try opening the link directly in your browser.';
function restartPlayback() {
  if (autoplayCheck) stop();
  if (pendingPlay) {
    stop();
    return play(false);
  }
  if (!ws && !reconnect) return;
  stop(undefined, true);
  attempts = 0;
  requestPlaybackSession();
  // Unlock Web Audio in the tap gesture, before waiting for the old stream to close.
  if (adaptive()) {
    try {
      ctx ??= output();
    } catch {
      return stop(audioError)
    }
  } else {
    prepareWebRTC();
  }
  scheduleResume('Switching playback…', 100, 2);
}

for (const mode of modes) {
  const radio = document.querySelector('#' + mode.id);
  radio.disabled = mode.connection === 'rtc' && typeof RTCPeerConnection !== 'function';
  radio.onchange = () => {
    if (radio.disabled || !radio.checked) return;
    syncDevices.checked = false;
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
function clearFallback() {
  fallback.hidden = true;
  fallback.textContent = '';
  rtcNote.textContent = rtcGuidance;
  rtcNote.hidden = adaptive();
}
function showTransport() {
  musicNote.hidden = true;
  codec.parentElement.hidden = buffer.parentElement.hidden = !adaptive();
  codec.disabled = buffer.disabled = !adaptive() || syncDevices.checked;
  transport.disabled = syncDevices.checked;
  document.querySelector('#trimRow').hidden = document.querySelector('#trimNote').hidden =
      !syncDevices.checked;
  clearFallback();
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
  // Wait until the playback request is sent, even if the decoder is loading.
  if (ws?.readyState === 1 && ws.onmessage) {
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
let drawing = false, lastDraw = -Infinity, received = 0;

function draw(t) {
  if (document.hidden) {
    drawing = false;
    return;
  }
  if (t - lastDraw < 32 && !lowPower.checked) {
    requestAnimationFrame(draw);
    return
  }
  lastDraw = t;
  if (t - received > 300) target.fill(0);
  // Cut the bars out of the canvas to reveal a CSS gradient. Its system
  // colours can change even while the waveform is idle, without reading them.
  paint.globalCompositeOperation = 'source-over';
  paint.fillRect(0, 0, 800, 300);
  paint.globalCompositeOperation = 'destination-out';
  paint.lineWidth = 10;
  paint.lineCap = 'round';
  paint.beginPath();
  let moving = false;
  for (let i = 0; i < 40; i++) {
    const diff = target[i] - bars[i];
    bars[i] += diff * (lowPower.checked ? 1 : diff > 0 ? .60 : .22);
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
  if (drawing) {
    if (lowPower.checked) setTimeout(() => requestAnimationFrame(draw), 250);
    else requestAnimationFrame(draw);
  }
}

function spectrum(frame) {
  if (frame && (document.hidden || lowPower.checked && performance.now() - received < 240)) return;
  received = performance.now();
  for (let i = 0; i < 40; i++)
    target[i] = frame ? (frame.charCodeAt(i + 4) - 33) / 90 : 0;
  if (!drawing) {
    drawing = true;
    requestAnimationFrame(draw)
  }
}
function colourCanvas() {
  // Read only the page's fixed background token, never the native accent.
  paint.fillStyle = getComputedStyle(document.documentElement).getPropertyValue('--canvas').trim();
  if (!drawing) spectrum(null);
}
colourCanvas();
for (const query of ['(prefers-color-scheme: light)', '(forced-colors: active)'])
  window.matchMedia?.(query).addEventListener?.('change', colourCanvas);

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
// Check unmuted playback on the same element that will receive WebRTC.
// Keep it active through negotiation without restarting a 10 ms loop.
// 3.5 s of mono 8 kHz PCM. The header includes the first silent sample,
// followed by 9333 groups of three. No network request or audible tone.
function prepareElement() {
  audio.src = 'data:audio/wav;base64,UklGRoRtAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YWBtAACA' +
      'gICA'.repeat(9333);
  return Promise.resolve(audio.play()).then(() => true, () => false);
}

function prepareWebRTC() {
  if (!audio.getAttribute('src')) prepareElement();
  // Safari may only let Web Audio start inside the original Play gesture.
  // Keep that output available until WebRTC has actually started playing.
  try {
    ctx ??= output();
  } catch {
    // WebRTC can work without Web Audio.
  }
}

function resetElement() {
  audio.pause?.();
  audio.removeAttribute('src');
  audio.srcObject = null;
}

let autoplayCheck, wakeTimer;
function tryAutoplay() {
  // Some browsers leave resume() pending until a user gesture. Keep Play
  // available and never steal the PC output while awaiting permission.
  const check = autoplayCheck = setTimeout(() => {
    if (autoplayCheck === check) stop();
  }, adaptive() ? 1500 : 3000);
  const ready = allowed => {
    if (autoplayCheck !== check) return;
    clearTimeout(check);
    autoplayCheck = null;
    if (!allowed || document.hidden || options.open || document.activeElement === deviceName)
      return stop();
    // The automatic request must respect a desktop Stop during pairing.
    play(true);
  };
  try {
    if (!adaptive()) return prepareElement().then(ready);
    ctx = output();
    if (ctx.state === 'running') return ready(true);
    const local = ctx;
    local.onstatechange = () => {
      if (local.state === 'running') ready(true);
    };
  } catch {
    ready(false);
  }
}

let trackPrompt;
function clearTrackPrompt() {
  clearTimeout(trackPrompt?.timeout);
  trackPrompt = null;
}

function finishTrackPrompt() {
  clearTrackPrompt();
  setAction(pc.connectionState === 'connected' ? 'Stop Stream' : 'Cancel');
  info.textContent = 'Connecting…';
  showRTCStatus();
}

async function playTrack(peer) {
  if (trackPrompt) return;
  const stream = audio.srcObject;
  requestPlaybackSession();
  try {
    await audio.play();
  } catch (error) {
    // A late rejection from a replaced track must never stop its successor.
    if (pc !== peer || audio.srcObject !== stream || !audio.paused || document.hidden || trackPrompt)
      return;
    if (error?.name !== 'NotAllowedError') return stop(audioError);
    // A phone may require a gesture on the live MediaStream itself. Keep
    // it attached briefly so tapping Play can start it synchronously.
    trackPrompt = {timeout: setTimeout(() => stop(), 8000), starting: false};
    setAction('Play');
    info.textContent = 'Tap Play to allow audio on this device.';
  }
}

function wakeContext(local) {
  clearTimeout(wakeTimer);
  if (local !== ctx || local.state === 'running' || document.hidden) return;
  // The browser can interrupt playback on a phone call or screen lock.
  // Try to recover in place before returning to the single Play button.
  wakeTimer = setTimeout(() => {
    if (local === ctx && local.state !== 'running' && !document.hidden) stop();
  }, 1500);
  return local.resume()?.catch(() => {});
}

let lastSound = 0, update = 0;

function closeOutput() {
  previousOutput = null;
  if (!ctx) return;
  ctx.onstatechange = null;
  ctx.close();
  ctx = null;
}

function stop(msg = pairToken ? pairedStatus : 'Pairing…', switching = false) {
  autoStart = pendingPlay = false;
  clearTrackPrompt();
  clearTimeout(autoplayCheck);
  clearTimeout(wakeTimer);
  autoplayCheck = null;
  disconnectControls();
  showSlowTimers(false);
  sharing = null;
  sharingStatus();
  clearInterval(beat);
  clearInterval(probe);
  clearTimeout(disconnectTimer);
  clearTimeout(reconnect);
  reconnect = null;
  stats.textContent = '';
  quality.textContent = '';
  spectrum(null);
  if (switching && player) {
    // Cancel the previous queue before the unlocked context is reused.
    player.reset();
    previousOutput = player;
  }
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
    cancelIceGathering();
    pc.close();
    pc = null
  }
  resetElement();
  if (switching) {
    if (ctx) ctx.onstatechange = null;
    return;
  }
  closeOutput();
  clearFallback();
  setAction('Play');
  info.textContent = msg
}

function selectAdaptive(reason = 'WebRTC unavailable', {detail = reason, network = false} = {}) {
  transport.value = 'adaptive';
  showTransport();
  const help = network ? 'For UDP 8090, see Settings → Set up firewall on your PC.' : '';
  rtcNote.textContent = detail + '. Using Adaptive.' + (help ? ' ' + help : '');
  rtcNote.hidden = false;
  // Audio, mute and silence updates replace the main status. Keep the
  // reason visible alongside it even with playback stats switched off.
  if (!document.hidden) {
    fallback.textContent = 'Using Adaptive. ' + reason + '.' + (help ? '\n' + help : '');
    fallback.hidden = false;
  }
}

function fallbackRTC(starting = false, reason, diagnosis) {
  if (adaptive()) return;
  attempts = 0;
  stop('WebRTC unavailable. Select Play for Adaptive.', !document.hidden);
  selectAdaptive(reason, diagnosis);
  // During setup there is no route to restore. Allow one desktop poll for
  // the old socket to retire. A resume still honours Stop on the computer.
  if (!document.hidden) {
    if (starting) scheduleResume('Connecting…', 100, 2);
    else scheduleResume('WebRTC unavailable. Switching to Adaptive…', 400);
  }
}

function stoppedByPC(socket) {
  if (ws !== socket) return;
  attempts = 0;
  stop('Stopped on PC. Select Play to restart.');
}
btn.onclick = async () => {
  if (recovery) return unpair('Reconnection cancelled. Select Play to pair again.');
  const prompt = trackPrompt;
  if (!prompt || prompt.starting) return play(false);
  prompt.starting = true;
  setAction('Cancel');
  info.textContent = 'Starting audio…';
  requestPlaybackSession();
  try {
    await audio.play();
    if (prompt === trackPrompt) finishTrackPrompt();
  } catch {
    if (prompt === trackPrompt) stop(audioError);
  }
};

function play(resuming, handoffRetries = 0) {
  if (!resuming) {
    autoStart = false;
    if (autoplayCheck) stop();
    attempts = 0;
  }
  if (ws || reconnect || pendingPlay) {
    attempts = 0;
    return stop()
  }
  requestPlaybackSession();
  if (!resuming) saveDeviceName();
  if (!adaptive()) prepareWebRTC();
  if (!pairToken || mixerTimer) {
    if (resuming) return stop(pairingLost);
    pendingPlay = true;
    setAction('Cancel');
    // Unlock Web Audio in the original gesture, before waiting for the PC.
    if (adaptive()) {
      try {
        ctx ??= output();
      } catch {
        return stop(audioError);
      }
    }
    pair();
    return;
  }
  report.textContent = 'Measuring…';
  quality.textContent = 'Checking connection…';
  document.querySelector('#outputHint').hidden = true;
  stats.dataset.stream = '';
  setAction('Cancel');
  info.textContent = 'Connecting…';
  let health, socket, lastSync = -Infinity, clockRequest;
  function timedOut() {
    const diagnosis = setupTimeout(pc, health);
    // Only the network check after an answer can indicate a UDP problem.
    // Tell the PC before the old socket closes without delaying fallback.
    if (diagnosis.network && !document.hidden && socket.readyState === 1)
      socket.send('rtc:timeout');
    fallbackRTC(true, 'WebRTC timed out', diagnosis);
  }
  function watchPeer(peer) {
    health = monitorRTC(peer);
    timer = setTimeout(() => {
      if (pc === peer) fallbackRTC(true, 'WebRTC setup timed out')
    }, 8000);
  }
  function resync() {
    if (ws !== socket || socket.readyState !== 1 || performance.now() - lastSync < 60000) return;
    lastSync = performance.now();
    const previous = pc;
    try {
      pc = createPeer();
      previous.ontrack = previous.onconnectionstatechange = null;
      cancelIceGathering();
      resetElement();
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
        pc = createPeer()
      } catch {
        resetElement();
        selectAdaptive()
      }
    }
    if (adaptive()) {
      ctx ??= output();
      player = new Playout(ctx, Number(buffer.value), Number(trim.value) || 0, previousOutput);
      previousOutput = null;
      const local = ctx, current = player;
      player.setHidden(document.hidden);
      player.tick(performance.now());
      probe = setInterval(() => {
        if (player !== current) return;
        const now = performance.now();
        player.tick(now);
        showSlowTimers(player.slowTimers(now));
        // Flush the final ACK even when a burst ends during the throttle interval.
        acknowledge(now);
        clockRequest?.(now);
      }, 100);
      local.onstatechange = () => {
        if (player !== current) return;
        if (local.state === 'interrupted' || local.state === 'suspended') player.pause();
        wakeContext(local);
      };
      timer = setTimeout(() => {
        if (player === current)
          stop(current.sync && current.lastSeq !== null ?
              'Unable to sync devices. Check Wi-Fi and speaker delay or choose another preset.' :
              'No audio received. Check the PC window and rescan the latest code.');
      }, 8000);
    } else {
      watchPeer(pc);
    }
    socket = ws = openSocket();
    socket.binaryType = 'arraybuffer';
    socket.onopen = async () => {
      if (ws !== socket) return;
      if (player && ctx.state !== 'running') {
        const local = ctx;
        await wakeContext(local);
        if (ws !== socket || ctx !== local || socket.readyState !== 1) return;
        if (local.state !== 'running') return stop();
      }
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
          'listen:' + pairToken + ':' + (resuming ? 'resume:' : '') +
          initialGain() + (player?.sync ? 'sync:' : '') + (eq.checked ? 'eq:' : '') +
          (player?.video ? 'video:' : '') +
          (adaptive() ? codec.value : opus.value === 'fixed256' ? 'rtc256' : opus.value));
      if (pc) {
        clearTimeout(timer);
        timer = setTimeout(() => {
          if (ws === socket && pc) timedOut();
        }, 1800);
      }
      bytes = 0;
      let since = performance.now(), lastReply = since, pingId = 0;
      const pendingPings = new Map();
      let clockReply;
      if (player?.sync) {
        let id = 0, sent = -Infinity, replied = 0;
        const started = since;
        // Acquire a low-delay sample quickly, then track skew every two seconds.
        clockRequest = now => {
          if (socket.readyState !== 1 || now - sent < (id < 4 ? 200 : 2000)) return;
          if (now - (player.anchor?.mid ?? started) > 20000)
            return stop('Unable to sync devices. Check Wi-Fi or choose another preset.');
          socket.send('clock:' + ++id);
          sent = now;
        };
        clockReply = data => {
          const match = /^clock:(\d+):(\d{1,10})$/.exec(data);
          if (match && Number(match[1]) === id && Number(match[2]) <= 0xffffffff && replied !== id) {
            player.observeClock(Number(match[2]), sent, performance.now());
            replied = id;
          }
        };
        clockRequest(since);
      }
      beat = setInterval(() => {
        if (socket !== ws || socket.readyState !== 1) return;
        const now = performance.now();
        if (now - lastReply > 7500) return lost(socket);
        refreshMedia();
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
          stats.dataset.stream = 'Adaptive · ' + rate + ' kbps · ' + ms(player.queued) + ' queued';
          adaptiveQuality(player);
          report.textContent = diagnostics(player)
        } else {
          stats.dataset.stream = rtcTarget(health);
          rtcStats(pc, health, elapsed, resync)
        }
      }, 2000);
      socket.onmessage = async e => {
        if (ws !== socket) return;
        if (e.data === 'stopped') return stoppedByPC(socket);
        if (typeof e.data === 'string' && e.data.startsWith('clock:')) return clockReply?.(e.data);
        if (typeof e.data === 'string' && e.data.startsWith('bitrate:')) {
          if (pc && health.auto && /^bitrate:(128000|256000)$/.test(e.data)) {
            health.bitrate = Number(e.data.slice(8));
            health.pendingRate = null;
            stats.dataset.stream = rtcTarget(health);
          }
          return;
        }
        if (typeof e.data === 'string' && controlReply(e.data)) return;
        if (e.data === 'ack?') {
          if (player && player.lastSeq !== null && socket.readyState === 1) {
            socket.send('ack:' + player.lastSeq);
            player.acked = player.lastSeq;
            player.ackAt = performance.now();
          }
          return;
        }
        if (typeof e.data === 'string' && e.data.startsWith('viz:')) {
          if (pc && waitingForAudio()) return;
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
          else if (pc && !health.previous) {
            const rtt = Math.round(lastReply - sent);
            showQuality(rtt >= 180 ? 'Weak' : rtt >= 80 ? 'Fair' : 'Good', rtt + ' ms control RTT');
          }
          if (sharing && sent >= sharing.since) sharing.rtt = Math.round(lastReply - sent);
          stats.textContent = stats.dataset.stream + ' · ' + Math.round(lastReply - sent) +
              (player ? ' ms RTT' : ' ms control RTT') +
              (player ? ' · ' + player.gaps + (player.gaps === 1 ? ' gap' : ' gaps') : '');
          return
        }
        if (typeof e.data !== 'string') {
          attempts = 0;
          bytes += e.data.byteLength;
          pcm(e.data);
          if (player && (!player.sync || !player.pending)) clearTimeout(timer);
          return;
        }
        if (e.data.startsWith('Error')) {
          // The audio socket can report a lost pairing before the browser
          // observes the close on its idle control connection.
          if (e.data === 'Error: Pairing expired.') return pairingInterrupted();
          if (e.data === 'Error: All device slots are in use.') return stop(slotsFull);
          // The new socket can overtake the old socket's close on Wi-Fi.
          // Retry only this handoff, retaining the tap and the Stop barrier.
          if (handoffRetries && (player?.lastSeq === null || pc && health.progressAt === null) &&
              !document.hidden &&
              (e.data === 'Error: Device already streaming.' ||
               e.data === 'Error: Restoring PC audio.')) {
            stop(undefined, true);
            return scheduleResume('Connecting…', 150, handoffRetries - 1);
          }
          if (e.data === 'Error: Device already streaming.')
            return stop('This device is still streaming. Wait a moment and select Play again.');
          if (e.data === 'Error: Restoring PC audio.') return lost(socket);
          if (pc && e.data === 'Error: WebRTC timed out. Select Adaptive.') return timedOut();
          if (pc) return fallbackRTC(health.progressAt === null);
          return stop(e.data)
        }
        try {
          await answerOffer(pc, e.data, socket, health)
        } catch {
          if (socket === ws) fallbackRTC(true, 'WebRTC negotiation failed')
        }
      }
      if (optedIn) setSharing();
    };
  } catch {
    if (adaptive())
      stop(audioError);
    else
      fallbackRTC()
  }
};
document.addEventListener('visibilitychange', () => {
  refreshMedia();
  if (document.hidden && recovery) return unpair(pairingLost);
  if (document.hidden && (autoplayCheck || trackPrompt)) return stop();
  if (pc && audio.srcObject) {
    if (!audio.paused) requestPlaybackSession();
    else if (!document.hidden) playTrack(pc);
  }
  player?.setHidden(document.hidden);
  if (ctx && player) wakeContext(ctx);
});
