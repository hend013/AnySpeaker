// Publish only what the active listener can already see. The phone owns
// the media card and can decline any part of the Media Session API.
const lockScreen = (() => {
  let session, published, companion;
  const actions = ['play', 'pause', 'previoustrack', 'nexttrack', 'stop'];

  function handler(action, callback) {
    try {
      session.setActionHandler(action, callback);
    } catch {
      // Support varies per action, even when metadata is available.
    }
  }

  function start(socket) {
    try {
      if (!navigator.mediaSession || typeof MediaMetadata !== 'function') return;
      session = navigator.mediaSession;
    } catch {
      return;
    }
    // Leave the live output in charge of playback. In WebKit declaring a
    // second playing session can turn a screen lock into a pause action
    // and unlocking into a play action. Artwork needs only metadata.
    if (!/Android/.test(navigator.userAgent) || !/Chrome\//.test(navigator.userAgent)) return;

    // Android Chrome needs a regular media element to expose a card for
    // live streams. Only this element needs our own playback controls.
    try {
      // Eight seconds of silent 8-bit mono PCM at 8 kHz, entirely local.
      companion = new Audio('data:audio/wav;base64,UklGRiT6AABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQD6AACA' +
          'gICA'.repeat(21333));
      companion.loop = true;
      companion.play().catch(() => {});
      session.setPositionState?.({duration: Infinity, position: 0, playbackRate: 1});
    } catch {
      if (!companion) return;
    }
    for (const action of actions) {
      handler(action, () => {
        if (!connectedControls() || controlSocket !== socket) return;
        if (action === 'stop') return stop();
        if (action === 'previoustrack') return mediaKey(previousTrack, 'previous');
        if (action === 'nexttrack') return mediaKey(nextTrack, 'next');
        if (action === 'pause' && playPause.disabled) return stop();
        mediaKey(playPause, action);
      });
    }
  }

  function playback(paused) {
    if (!companion) return;
    const state = paused ? 'paused' : 'playing';
    try {
      if (session.playbackState !== state) session.playbackState = state;
    } catch {
      // Some browsers manage playback state themselves.
    }
  }

  function update(title, artist, album, cover) {
    if (!session || !connectedControls()) return;
    title ||= document.title;
    const src = cover || document.querySelector('link[rel="icon"]').href;
    // Position snapshots arrive every 850 ms. Replacing the metadata each
    // time forces the phone to reload artwork and can make the card blink.
    if (published && published.title === title && published.artist === artist &&
        published.album === album && published.src === src) return;
    try {
      session.metadata = new MediaMetadata({
        title, artist, album, artwork: [{src, type: cover ? 'image/jpeg' : 'image/png'}]
      });
      published = {title, artist, album, src};
    } catch {
      // Never leave a previous track visible if the replacement fails.
      published = null;
      try { session.metadata = null; } catch {}
    }
  }

  function end() {
    if (!session) return;
    if (companion) {
      companion.pause();
      companion.removeAttribute('src');
      companion.load();
      companion = null;
      try { session.setPositionState?.(); } catch {}
      for (const action of actions) handler(action, null);
      try { session.playbackState = 'none'; } catch {}
    }
    try { session.metadata = null; } catch {}
    published = session = null;
  }

  return {start, playback, update, end, get hasControls() { return !!companion; }};
})();
