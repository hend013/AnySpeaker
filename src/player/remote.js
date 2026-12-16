const remote = document.querySelector('#remote');
const transportKeys = document.querySelector('.transportKeys');
const originRow = document.querySelector('.origin');
const spectrumPanel = document.querySelector('.spectrum');
const previousTrack = document.querySelector('#previousTrack');
const playPause = document.querySelector('#playPause');
const nextTrack = document.querySelector('#nextTrack');
const mediaStatus = document.querySelector('#mediaStatus');
let controlSocket, mediaPlaying = false, mediaPaused = false;
let lastMediaReply = 0;

function connectedControls() {
  return controlSocket && controlSocket === ws && controlSocket.readyState === 1;
}

// Pairing and receiving visualiser frames can both precede local playback.
function updateSpectrumVisibility() {
  const playing = pc ? audio.srcObject && !audio.paused && !waitingForAudio() :
      player && ctx.state === 'running' && !player.pending;
  const hidden = !playing || mediaPaused || !connectedControls();
  if (spectrumPanel.hidden !== hidden) spectrumPanel.hidden = hidden;
}

// Transport status and seek permissions arrive on separate sockets. A
// stopped player can still advertise Play even when it has no media.
function updateMediaBar() {
  const hidden = !(mediaPlaying || mediaPaused) || (transportKeys.hidden && !mediaView.canSeek);
  if (remote.hidden === hidden) return;
  if (hidden) mediaView.cancelSeek();
  remote.hidden = hidden;
}

function showMedia(state) {
  mediaPlaying = state?.playing === true;
  mediaPaused = state?.paused === true;
  updateSpectrumVisibility();
  playPause.classList.toggle('playing', mediaPlaying);
  playPause.setAttribute('aria-label', mediaPlaying ? 'Pause' : 'Play');
  const active = mediaPlaying || mediaPaused;
  playPause.disabled = !active || state.toggle !== true;
  previousTrack.disabled = !active || state.previous !== true;
  nextTrack.disabled = !active || state.next !== true;
  transportKeys.hidden = playPause.disabled && previousTrack.disabled && nextTrack.disabled;
  updateMediaBar();
  const message = state?.error || '';
  if (mediaStatus.textContent !== message) mediaStatus.textContent = message;
  if (connectedControls()) {
    lockScreen.playback(mediaPaused);
    showRTCStatus();
  }
}

function showStreamStatus(message) {
  updateSpectrumVisibility();
  if (message) {
    if (info.textContent !== message) info.textContent = message;
    return;
  }
  showComputer(mediaPaused ? 'Media paused on ' : 'Playing from ');
}

function showComputer(label) {
  if (info.textContent === label + computerName) return;
  const host = document.createElement('bdi');
  host.textContent = computerName;
  info.replaceChildren(label, host);
}

function mediaKey(button, action) {
  if (!connectedControls() || button.disabled) return;
  controlSocket.send('media:' + action);
}

previousTrack.onclick = () => mediaKey(previousTrack, 'previous');
playPause.onclick = () => mediaKey(playPause, mediaPlaying ? 'pause' : 'play');
nextTrack.onclick = () => mediaKey(nextTrack, 'next');

function refreshMedia() {
  // The PC player and available actions can change while the phone is locked.
  if (!connectedControls() || (document.hidden && !lockScreen.hasControls)) return;
  if (performance.now() - lastMediaReply > 5000) showMedia(null);
  controlSocket.send('media:status');
}

function controlReply(message) {
  // Ignore legacy volume replies on the playback socket.
  if (message.startsWith('volume:')) return true;
  if (!message.startsWith('media:')) return false;
  if (!connectedControls()) return true;
  try {
    const state = JSON.parse(message.slice(6));
    if (typeof state?.available !== 'boolean') return true;
    lastMediaReply = performance.now();
    showMedia(state.available ? state : null);
  } catch {
    // A malformed control reply must never interrupt the audio or SDP exchange.
  }
  return true;
}

function connectControls(socket) {
  if (socket === controlSocket) return;
  controlSocket = socket;
  lockScreen.start(socket);
  lastMediaReply = performance.now();
  showMedia(null);
  originRow.classList.toggle('connected', true);
  mediaView.show();
  refreshMedia();
}

function disconnectControls() {
  controlSocket = null;
  lockScreen.end();
  mediaView.clear();
  originRow.classList.toggle('connected', false);
  showMedia(null);
}
