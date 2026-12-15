// The PC sends snapshots on the pairing socket. Only a live stream may
// display them or seek. The page never saves them to browser storage.
const mediaView = (() => {
  const panel = document.querySelector('#nowPlaying'), cover = document.querySelector('#cover');
  const state = document.querySelector('#trackState'), source = document.querySelector('#trackSource');
  const title = document.querySelector('#trackTitle'), artist = document.querySelector('#trackArtist');
  const album = document.querySelector('#trackAlbum'), timeline = document.querySelector('#timeline');
  const elapsed = document.querySelector('#elapsed'), duration = document.querySelector('#duration');
  const seek = document.querySelector('#seek'), progress = document.querySelector('#progress');
  let track, ticker, preview, dragging;

  function text(node, value) {
    const label = typeof value === 'string' ? value.trim() : '';
    if (node.textContent !== label) node.textContent = label;
  }

  function time(ms) {
    const seconds = Math.floor(ms / 1000);
    const pad = n => String(n).padStart(2, '0');
    const minutes = Math.floor(seconds / 60);
    return (minutes < 60 ? minutes : Math.floor(minutes / 60) + ':' + pad(minutes % 60)) +
        ':' + pad(seconds % 60);
  }

  function position(ms) {
    const label = time(ms);
    text(elapsed, track.durationMs ? label : 'Elapsed ' + label);
    if (!track.durationMs) return;
    const bar = seek.disabled ? progress : seek;
    if (!preview) bar.value = String(ms);
    const description = label + ' of ' + duration.textContent;
    if (bar.getAttribute('aria-valuetext') !== description)
      bar.setAttribute('aria-valuetext', description);
  }

  function tick() {
    if (!track || preview || track.positionMs === null) return;
    const delta = (performance.now() - track.received) * track.rate;
    const ms = Math.max(0, Math.round(track.positionMs + delta));
    position(track.durationMs ? Math.min(ms, track.durationMs) : ms);
  }

  function publish() {
    lockScreen.update(title.textContent, artist.textContent, album.textContent,
        cover.hidden ? null : cover.getAttribute('src'));
  }

  function show() {
    publish();
    if (!track || !connectedControls()) return;
    lockScreen.playback(track.paused);
    panel.hidden = false;
    const known = track.positionMs !== null;
    const range = known && !!track.durationMs;
    timeline.hidden = !known && !track.durationMs;
    text(duration, track.durationMs ? (known ? '' : 'Duration ') + time(track.durationMs) : '');
    if (!known) text(elapsed, '');
    seek.disabled = seek.hidden = !range || !track.canSeek;
    progress.hidden = !range || !seek.disabled;
    if (seek.disabled) preview = null;
    if (range && Number(seek.max) !== track.durationMs) seek.max = progress.max = track.durationMs;
    tick();
    if (!ticker && known && track.rate) ticker = setInterval(tick, 250);
    if (ticker && (!known || !track.rate)) {
      clearInterval(ticker);
      ticker = null;
    }
  }

  function clear(replacing = false) {
    clearInterval(ticker);
    ticker = track = preview = null;
    if (dragging) dragging = 'cancelled';
    panel.hidden = timeline.hidden = cover.hidden = true;
    cover.removeAttribute('src');
    for (const node of [state, source, title, artist, album, elapsed, duration]) text(node, '');
    for (const bar of [seek, progress]) {
      bar.hidden = true;
      bar.value = 0;
      bar.max = 1;
      bar.removeAttribute('aria-valuetext');
    }
    seek.disabled = true;
    if (!replacing) publish();
  }

  function update(json) {
    // The first snapshot can arrive while WebRTC is still negotiating.
    // Keep it hidden until connectControls confirms playback.
    if (ws?.readyState !== 1) return;
    let item;
    try {
      item = JSON.parse(json);
    } catch {
      return clear();
    }
    if (typeof item?.id !== 'string' || !/^[0-9a-f]{32}$/.test(item.id) ||
        !(item.playing === true || item.paused === true)) return clear();
    if (track?.id !== item.id) clear(true);
    const valid = ms => Number.isSafeInteger(ms) && ms >= 0;
    track = {
      id: item.id,
      paused: item.paused === true,
      positionMs: valid(item.positionMs) ? item.positionMs : null,
      durationMs: valid(item.durationMs) ? item.durationMs : null,
      canSeek: item.canSeek === true,
      received: performance.now(),
      rate: item.paused ? 0 : Number.isFinite(item.rate) ? item.rate : 1
    };
    text(state, item.paused ? 'Paused' : 'Playing');
    text(source, item.source);
    text(title, item.title);
    text(artist, item.artist);
    text(album, item.album);
    show();
  }

  function artwork(data) {
    // Only accept a matching inline JPEG. Never load a player-supplied URL.
    if (!track || ws?.readyState !== 1 || !data.startsWith(track.id + ':')) return;
    const bytes = data.slice(track.id.length + 1);
    // The PC caps thumbnails at 48 KiB before base64 encoding.
    if (bytes.length > 64 * 1024 || bytes.length % 4 ||
        !/^\/9j\/[A-Za-z0-9+/]*={0,2}$/.test(bytes)) return;
    cover.src = 'data:image/jpeg;base64,' + bytes;
  }
  cover.onload = () => {
    cover.hidden = !track || !cover.naturalWidth;
    publish();
  };
  cover.onerror = () => {
    cover.hidden = true;
    cover.removeAttribute('src');
    publish();
  };

  // Native range controls handle touch, mouse and keyboard. Keep incoming
  // snapshots away from the thumb and commit just once on release.
  seek.onpointerdown = () => { dragging = track?.id; };
  seek.onpointerup = seek.onkeydown = () => { dragging = null; };
  seek.oninput = () => {
    if (!connectedControls() || seek.disabled || !track) return;
    if (dragging && dragging !== track.id) return tick();
    preview = track.id;
    position(Number(seek.value));
  };
  seek.onchange = () => {
    const id = preview;
    preview = null;
    if (!id || id !== track?.id || !connectedControls() || seek.disabled) return;
    const ms = Math.round(Number(seek.value));
    if (!Number.isSafeInteger(ms) || ms < 0 || ms > track.durationMs) return tick();
    controlSocket.send('media:seek:' + id + ':' + ms);
    track.positionMs = ms;
    track.received = performance.now();
    tick();
  };
  seek.onpointercancel = seek.onblur = () => {
    dragging = preview = null;
    tick();
  };

  return {update, artwork, show, clear};
})();
