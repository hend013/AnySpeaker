// A pairing lasts for this page's connection, independently of a stream.
// Never put the token in a URL, browser storage, or a diagnostics report.
const pairedStatus = document.querySelector('#pairedTemplate').content.firstElementChild;
const closedStatus = document.querySelector('#closedTemplate').content.firstElementChild;
const pairingLost = 'Disconnected';
const slotsFull = 'All device slots are in use. Disconnect a device on the PC or close another player page, then try again.';
let linkClosed = false;
let pairSocket, pairToken, pairBeat, pendingPlay = null;
let ticket, recovery, retryPair, recoveryDeadline, probeNetwork;

// A single optional field moves into Settings for editing during playback.
const nameHome = document.querySelector('#nameHome');
const nameRow = document.querySelector('#nameRow');
const deviceName = document.querySelector('#deviceName');
// Send even a blank field once so the PC returns this pairing's "Device N".
let sentName = null, pendingNames = 0;
deviceName.value = '';
function saveDeviceName() {
  const value = Array.from(deviceName.value.trim()).slice(0, 32).join('');
  deviceName.value = value;
  if (!pairToken || pairSocket.readyState !== 1 || sentName === value) return;
  sentName = value;
  pendingNames++;
  pairSocket.send('name:' + value);
}
deviceName.onchange = saveDeviceName;
deviceName.onkeydown = event => {
  if (event.key === 'Enter' && !event.isComposing) {
    event.preventDefault();
    saveDeviceName();
    deviceName.blur();
  }
};

function finishPairing() {
  if (recovery) {
    clearRecovery();
    // Always use resume so a desktop Stop crossing the rejoin reply wins.
    if (document.hidden) return stop(pairedStatus);
    attempts = 0;
    return play(true, 2);
  }
  // Pairing alone never starts audio. Honour a Start Stream or Reconnect
  // and Resume request made while the pairing reply was in flight.
  if (pendingPlay) {
    pendingPlay = null;
    if (document.hidden) return stop(pairedStatus);
    return play(false);
  }
  info.replaceChildren(pairedStatus);
}

function openSocket(stream) {
  const url = 'ws://' + location.host + location.pathname.slice(0, -1) + '-stream';
  const protocol = 'anyspeaker-v3';
  let socket;
  if (stream && workerEnabled) {
    try {
      socket = workerSocket(url, protocol, codec.value, stream.video);
    } catch {
      workerEnabled = false;
    }
  }
  socket ??= new WebSocket(url, protocol);
  socket.onclose = ({code}) => {
    if (socket !== pairSocket && socket !== ws) return;
    // Disconnect closes both sockets. Whichever arrives first cancels all retries.
    if (code === 4002) return unpair('Disconnected by PC');
    if (socket === pairSocket) {
      // The desktop retires the private link on quit. A policy rejection
      // also needs a fresh link, unlike a dropped Wi-Fi connection.
      if (code === 1001 || code === 1008) return unpair(closedStatus);
      // GTK closes an expired heartbeat cleanly if the link has just
      // recovered. The reference server may drop the socket instead.
      if (code === 1000 || code === 1006) return pairingInterrupted();
      return unpair(pairingLost);
    }
    if (code === 4001) stoppedByPC(socket);
    else lost(socket);
  };
  return socket;
}

function closePair() {
  cancelSwitch();
  pendingSwitches = 0;
  clearInterval(pairBeat);
  probeNetwork = pairToken = null;
  if (pairSocket) {
    pairSocket.onopen = pairSocket.onmessage = pairSocket.onclose = null;
    pairSocket.close();
    pairSocket = null;
  }
}

function clearRecovery() {
  clearTimeout(retryPair);
  clearTimeout(recoveryDeadline);
  retryPair = recoveryDeadline = recovery = null;
}

function unpair(message) {
  if (linkClosed) return;
  // Offer a fresh pairing once. If it cannot reach the PC, point the
  // listener to the current QR code instead of offering the same retry.
  linkClosed = message === closedStatus || (pendingPlay === 'reconnect' && message === pairingLost);
  clearRecovery();
  closePair();
  ticket = null;
  deviceName.value = '';
  sentName = null;
  pendingNames = 0;
  stop(linkClosed ? closedStatus : message);
}

// A ticket is scoped to one page and one interrupted playback session.
// Never turn a failed rejoin into a new pairing or override a Stop.
function pairingInterrupted() {
  if (document.hidden || !recovery && (!ticket || !(ws || reconnect) || trackPrompt))
    return unpair(pairingLost);
  if (!recovery) {
    stop(undefined, true);
    recovery = {ticket};
    recoveryDeadline = setTimeout(() => unpair(pairingLost), 20000);
    setAction('Cancel');
  } else if (pairToken) {
    if (!ticket) return unpair(pairingLost);
    recovery.ticket = ticket;
  }
  ticket = null;
  closePair();
  if (pendingNames) sentName = null; // Retry an unacknowledged edit on rejoin.
  pendingNames = 0;
  info.textContent = 'Reconnecting…';
  clearTimeout(retryPair);
  retryPair = setTimeout(retryRecovery, 1000);
}

function retryRecovery() {
  if (!recovery || pairSocket) return;
  if (document.hidden) return unpair(pairingLost);
  clearTimeout(retryPair);
  retryPair = null;
  pair();
}

function networkChanged() {
  // Mobile browsers can retain a half-open socket after Wi-Fi changes.
  // Probe first so switching between working interfaces won't stop audio.
  if (recovery) retryRecovery();
  else probeNetwork?.();
}
window.ononline = networkChanged;
navigator.connection?.addEventListener?.('change', networkChanged);

function pair() {
  if (pairSocket || linkClosed) return;
  info.textContent = recovery || pendingPlay === 'reconnect' ? 'Reconnecting…' : 'Pairing…';
  let socket;
  try {
    socket = pairSocket = openSocket();
  } catch {
    return pairingInterrupted();
  }
  // A page restored from the browser cache starts a new idle pairing.
  if (!recovery && !pendingPlay) setAction(startLabel);
  let lastReply = performance.now(), pingId = 0, acknowledged = 0;
  socket.onopen = () => {
    if (socket === pairSocket) socket.send(recovery ? 'rejoin:' + recovery.ticket : 'pair');
  };
  socket.onmessage = ({data}) => {
    if (socket !== pairSocket) return;
    if (!pairToken && typeof data === 'string' && /^paired:[0-9a-f]{32}$/.test(data)) {
      pairToken = data.slice(7);
      lastReply = performance.now();
      socket.send('now');
      socket.send('reconnect');
      socket.send('appearance');
      if (!deviceName.value || document.activeElement !== deviceName) saveDeviceName();
      finishPairing();
    } else if (pairToken && data === 'switch:ready') {
      switchReady();
    } else if (pairToken && typeof data === 'string' && /^reconnect:[0-9a-f]{32}$/.test(data)) {
      ticket = data.slice(10);
    } else if (pairToken && typeof data === 'string' && data.startsWith('appearance:')) {
      updateAppearance(data);
    } else if (pairToken && typeof data === 'string' && data.startsWith('now:')) {
      mediaView.update(data.slice(4));
    } else if (pairToken && typeof data === 'string' && data.startsWith('cover:')) {
      mediaView.artwork(data.slice(6));
    } else if (pairToken && typeof data === 'string' && data.startsWith('named:')) {
      // Replies are ordered. Leave a newer edit untouched until submitted.
      if (pendingNames) pendingNames--;
      if (!pendingNames && deviceName.value === sentName) {
        deviceName.value = sentName = data.slice(6);
      }
    } else if (pairToken && typeof data === 'string' && /^pong:\d+$/.test(data)) {
      // A delayed reply may arrive after another ping has gone out.
      const id = Number(data.slice(5));
      if (id > acknowledged && id <= pingId) {
        acknowledged = id;
        lastReply = performance.now();
      }
    } else if (typeof data === 'string' && data.startsWith('Error: ')) {
      if (recovery && data === 'Error: Device already streaming.') return pairingInterrupted();
      if (recovery) return unpair(pairingLost);
      if (data === 'Error: Pairing expired.') return unpair(pairingLost);
      unpair(data === 'Error: All device slots are in use.' ? slotsFull : data.slice(7));
    }
  };
  probeNetwork = () => {
    if (socket !== pairSocket) return;
    if (performance.now() - lastReply > (recovery ? 3500 : 8500)) return pairingInterrupted();
    if (pairToken && socket.readyState === 1) {
      socket.send('ping:' + ++pingId);
    }
  };
  pairBeat = setInterval(probeNetwork, 2000);
}

window.onpagehide = () => {
  optedIn = share.checked = false;
  unpair(pairingLost);
};
window.onpageshow = event => {
  if (event.persisted) pair();
};
pair();
