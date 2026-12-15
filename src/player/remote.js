// The media keys and master volume affect everyone. The PC sets a separate
// gain for each paired device, which is preserved across stream restarts.
const remote = document.querySelector('#remote');
const previousTrack = document.querySelector('#previousTrack');
const playPause = document.querySelector('#playPause');
const nextTrack = document.querySelector('#nextTrack');
const mediaStatus = document.querySelector('#mediaStatus');
const volumeDown = document.querySelector('#volumeDown');
const volumeUp = document.querySelector('#volumeUp');
const volumeSlider = document.querySelector('#volume');
const volumeLevel = document.querySelector('#volumeLevel');
const deviceLevel = document.querySelector('#deviceLevel');
let controlSocket, mediaPlaying = false, mediaPaused = false;
let gainPercent = 100, masterPercent = 100, levelRequest = 0, volumeTimer, mixerReady = false;
let lastMediaReply = 0;

function connectedControls() {
  return controlSocket && controlSocket === ws && controlSocket.readyState === 1;
}

function showMedia(state, message) {
  mediaPlaying = !!state?.playing;
  mediaPaused = !!state?.paused;
  playPause.classList.toggle('playing', mediaPlaying);
  playPause.setAttribute('aria-label', mediaPlaying ? 'Pause' : 'Play');
  playPause.disabled = !state?.toggle;
  previousTrack.disabled = !state?.previous;
  nextTrack.disabled = !state?.next;
  if (mediaStatus.textContent !== message) mediaStatus.textContent = message;
  if (connectedControls()) {
    lockScreen.playback(mediaPaused);
    showRTCStatus();
  }
}

function streamStatus() {
  if (!masterPercent) return 'Master volume muted';
  if (!gainPercent) return 'This device is muted on the PC';
  if (mediaPaused) return 'Media paused on ' + computerName;
  return playingStatus;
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
  if (performance.now() - lastMediaReply > 5000)
    showMedia(null, 'Computer media controls unavailable.');
  controlSocket.send('media:status');
}

function controlReply(message) {
  // Never apply legacy stream echoes to the independent pairing controls.
  if (message.startsWith('volume:')) return true;
  if (!message.startsWith('media:')) return false;
  if (!connectedControls()) return true;
  try {
    const state = JSON.parse(message.slice(6));
    if (typeof state?.available !== 'boolean') return true;
    lastMediaReply = performance.now();
    showMedia(state.available ? state : null,
        state.error || (state.available ? '' : 'Open a compatible media player on your PC to use these controls.'));
  } catch {
    // A malformed control reply must never interrupt the audio or SDP exchange.
  }
  return true;
}

function initialGain() {
  return gainPercent === 100 ? '' : 'gain:' + gainPercent + ':';
}

function showVolume() {
  // Linux can report amplification above 100%. Match the desktop slider's
  // write limit while displaying the actual level until the next edit.
  volumeSlider.value = String(Math.min(100, masterPercent));
  volumeSlider.disabled = !mixerReady;
  volumeLevel.textContent = masterPercent + '%';
  volumeSlider.setAttribute('aria-valuetext', volumeLevel.textContent);
  volumeDown.disabled = !mixerReady || masterPercent === 0;
  volumeUp.disabled = !mixerReady || masterPercent >= 100;
  const hint = !mixerReady ? 'Waiting for PC volume controls…' :
      gainPercent > 0 && gainPercent < 100 ? 'This device is set to ' + gainPercent + '% on the PC' : '';
  deviceLevel.hidden = !hint;
  if (deviceLevel.textContent !== hint) deviceLevel.textContent = hint;
  showRTCStatus();
}

function resetMixer() {
  clearTimeout(volumeTimer);
  volumeTimer = null;
  mixerReady = false;
  levelRequest = 0;
  gainPercent = masterPercent = 100;
  showVolume();
}

function receiveMix(message) {
  const match = /^mix:(\d{1,10}):(\d{1,3}):(\d{1,3})$/.exec(message);
  if (!match) return false;
  const [ack, personal, master] = match.slice(1).map(Number);
  if (ack !== levelRequest || personal > 100 || master > 255) return false;
  // Always accept the PC's personal gain. Protect just the unsent part of
  // a master-volume drag when the PC or another listener makes an edit.
  gainPercent = personal;
  if (!volumeTimer) masterPercent = master;
  mixerReady = true;
  showVolume();
  return true;
}

function sendVolume() {
  clearTimeout(volumeTimer);
  volumeTimer = null;
  if (!mixerReady || pairSocket?.readyState !== 1) return;
  levelRequest = (levelRequest + 1) >>> 0 || 1;
  pairSocket.send('master:' + levelRequest + ':' + masterPercent);
}

function changeVolume(percent, dragging = false) {
  if (!connectedControls() || !mixerReady || !Number.isFinite(percent)) return;
  const next = Math.min(100, Math.max(0, Math.round(percent)));
  if (next === masterPercent && !volumeTimer) return;
  masterPercent = next;
  showVolume();
  if (!dragging) sendVolume();
  else if (!volumeTimer) volumeTimer = setTimeout(sendVolume, 50);
}

volumeDown.onclick = () => changeVolume(masterPercent - 5);
volumeUp.onclick = () => changeVolume(masterPercent + 5);
volumeSlider.oninput = () => changeVolume(Number(volumeSlider.value), true);
volumeSlider.onchange = () => changeVolume(Number(volumeSlider.value));

function connectControls(socket) {
  if (socket === controlSocket) return;
  controlSocket = socket;
  lockScreen.start(socket);
  lastMediaReply = performance.now();
  showMedia(null, '');
  showVolume();
  remote.hidden = false;
  mediaView.show();
  refreshMedia();
}

function disconnectControls() {
  if (volumeTimer) sendVolume();
  controlSocket = null;
  lockScreen.end();
  mediaView.clear();
  remote.hidden = true;
  showMedia(null, '');
}
