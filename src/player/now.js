// The PC sends snapshots on the pairing socket. Only a live stream may
// display them or seek. The page never saves them to browser storage.
const mediaView = (() => {
  const panel = document.querySelector('#nowPlaying'), cover = document.querySelector('#cover');
  const state = document.querySelector('#trackState'), source = document.querySelector('#trackSource');
  const title = document.querySelector('#trackTitle'), artist = document.querySelector('#trackArtist');
  const album = document.querySelector('#trackAlbum'), timeline = document.querySelector('#timeline');
  const elapsed = document.querySelector('#elapsed'), duration = document.querySelector('#duration');
  const seek = document.querySelector('#seek'), progress = document.querySelector('#progress');
  const details = document.querySelector('#trackDetails');
  const toggle = document.querySelector('#trackToggle'), toggleLabel = document.querySelector('#trackToggleLabel');
  const fields = [source, title, artist, album];
  const motion = window.matchMedia?.('(prefers-reduced-motion: no-preference)');
  let track, ticker, preview, dragging;
  let expanded = false, measure = false;

  function text(node, value) {
    const label = typeof value === 'string' ? value.trim() : '';
    if (node.textContent === label) return;
    if (fields.includes(node)) {
      // Keep the same line (and its animation) across position updates.
      if (label) {
        const line = document.createElement('span');
        line.className = 'trackLine';
        const original = document.createElement('span');
        original.textContent = label;
        // The visual repeat must not double the accessible name, copied
        // text or the metadata read from textContent by the lock screen.
        const repeat = document.createElement('span');
        repeat.setAttribute('aria-hidden', 'true');
        repeat.dataset.repeat = label;
        line.append(original, repeat);
        node.replaceChildren(line);
      } else node.replaceChildren();
      measure = true;
    } else {
      node.textContent = label;
      if (node === state) measure = true;
    }
  }

  function checkOverflow() {
    if (panel.hidden) return;
    let clipped = false;
    for (const field of fields) {
      const line = field.firstElementChild;
      if (!line) continue;
      // Measure just the original, independent of the repeat and translation.
      const original = line.firstElementChild;
      const width = original.scrollWidth;
      const scroll = !expanded && original.clientWidth > 0 && width > original.clientWidth + 1;
      if (scroll) {
        clipped = true;
        // End exactly where the next copy starts, with a short reading gap.
        const distance = width + 36;
        const direction = getComputedStyle(field).direction === 'rtl' ? 1 : -1;
        line.style.setProperty('--travel', direction * distance + 'px');
        line.style.setProperty('--duration', distance / 32 + 's');
      }
      line.classList.toggle('scrolling', scroll);
    }
    if (!expanded) toggle.hidden = !clipped;
    measure = false;
  }

  function expand(open) {
    expanded = open;
    panel.classList.toggle('expanded', open);
    toggle.setAttribute('aria-expanded', String(open));
    toggleLabel.textContent = open ? 'Show less' : 'Show more';
  }
  // Track changes can hide and restore the same panel within one frame.
  // Leave periodic position and metadata refreshes completely still.
  function revealDetails() {
    if (!motion?.matches || document.hidden || panel.hidden) return;
    details.animate?.([{opacity: .35, transform: 'translateY(3px)'}, {opacity: 1, transform: 'none'}],
        {duration: 140, easing: 'ease-out'});
  }
  toggle.onclick = () => {
    expand(!expanded);
    checkOverflow();
    revealDetails();
  };
  // Artwork, rotation and font changes can resize the column between snapshots.
  if (typeof ResizeObserver === 'function') {
    const observer = new ResizeObserver(checkOverflow);
    observer.observe(details);
    observer.observe(source);
  } else window.addEventListener?.('resize', checkOverflow);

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
    if (bar === seek) seek.style.setProperty('--level', ms * 100 / track.durationMs + '%');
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
    const image = cover.hidden ? null : cover.getAttribute('src');
    lockScreen.update(title.textContent, artist.textContent, album.textContent, image);
  }

  function show() {
    publish();
    if (!track || !connectedControls()) return;
    lockScreen.playback(track.paused);
    panel.hidden = false;
    if (measure) checkOverflow();
    const known = track.positionMs !== null;
    const range = known && !!track.durationMs;
    timeline.hidden = !known && !track.durationMs;
    text(duration, track.durationMs ? (known ? '' : 'Duration ') + time(track.durationMs) : '');
    if (!known) text(elapsed, '');
    seek.disabled = seek.hidden = !range || !track.canSeek;
    progress.hidden = !range || !seek.disabled;
    if (seek.disabled) preview = null;
    updateMediaBar();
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
    if (expanded) expand(false);
    toggle.hidden = true;
    cover.removeAttribute('src');
    for (const node of [...fields, state, elapsed, duration]) text(node, '');
    for (const bar of [seek, progress]) {
      bar.hidden = true;
      bar.value = 0;
      bar.max = 1;
      bar.removeAttribute('aria-valuetext');
    }
    seek.disabled = true;
    if (!replacing) {
      publish();
      updateMediaBar();
    }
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
    const changed = track?.id !== item.id;
    const replacing = changed && !panel.hidden;
    if (changed) clear(true);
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
    if (replacing) revealDetails();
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
    checkOverflow();
  };
  cover.onerror = () => {
    cover.hidden = true;
    cover.removeAttribute('src');
    publish();
    checkOverflow();
  };

  // Native range controls handle touch, mouse and keyboard. Keep incoming
  // snapshots away from the thumb and commit just once on release.
  seek.onpointerdown = () => { dragging = track?.id; };
  seek.onpointerup = seek.onkeydown = () => { dragging = null; };
  seek.oninput = () => {
    if (!connectedControls() || remote.hidden || seek.disabled || !track) return;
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
  function cancelSeek() {
    dragging = preview = null;
    tick();
  }
  seek.onpointercancel = seek.onblur = cancelSeek;

  return {update, artwork, show, clear, cancelSeek, get canSeek() { return !!track && !seek.disabled; }};
})();
