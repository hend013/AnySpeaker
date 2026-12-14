# Audio routing and playback protocol

## Linux routing

The archive, AppImage and Flatpak use the same temporary output. Flatpak sets `media.category=Manager` only for the `pactl` commands that manage audio routing. The recorder reads the temporary output’s monitor. If the audio server denies routing, AnySpeaker stops and cleans up the temporary output.

The desktop selects a temporary virtual output and moves currently playing streams from the old default. A missing heartbeat starts cleanup after about nine seconds. The desktop stays responsive and reserves the listener slot until cleanup finishes. Each pactl command has a 1.5 second deadline followed by a 250 ms grace period. If routing fails, hover over **Check PC audio** for details and check the default output in the PC mixer. Both visualisers show the same live spectrum measured before compression, so the display can lead the sound by the buffered duration.

Both Linux builds own `org.anyspeaker.Window` on the local session bus while the window exists. The GNOME extension watches that name and focuses the owner's window. Plasma discovers the StatusNotifierItem through its tray watcher and calls `Activate` to show the window. On Wayland it can first pass a single-use token through `ProvideXdgActivationToken`. These actions leave playback unchanged.

When the user selects **Stop** on the PC, the PC sends `stopped` and closes the WebSocket with code 4001. Automatic retries prefix the requested mode with `resume:` so the PC can reject a retry even if the player missed the stop message. A manual Play request clears this restriction.

## Adaptive audio packets

The `anyspeaker-v3` WebSocket uses a 20-byte header for regular adaptive audio and a 24-byte header for Video sync. Fields are little-endian unsigned 32-bit values.

| Byte offset | Field |
| ---: | --- |
| 0 | Packet pull time in milliseconds from stream start |
| 4 | Desktop dispatch delay in milliseconds |
| 8 | Sequence number, including skipped packets |
| 12 | Unacknowledged audio in milliseconds, including this packet |
| 16 | Sample frames skipped by the PC since the previous transmission |
| 20 | Video sync only. Age of the first audio sample at pull in milliseconds, or `0xffffffff` when unavailable |

Video sync prefixes the adaptive mode with `video:`. The optional `eq:` prefix goes before the buffer mode, as in `eq:video:music` or `resume:eq:video:music`. Reports retain the codec name and set `preset_ms` to 48. The browser sends cumulative ACKs about every 40 ms, more often if a backlog arrives in a burst. The desktop allows 260 ms of unacknowledged audio, resumes after congestion at 96 ms or less and skips packets delayed over 80 ms in dispatch. When acknowledgements hold up the stream, the desktop sends a single `ack?` request per stall. The browser responds with the latest received sequence immediately, even if its usual timer is throttled.

The GTK app queues audio before processing spectrum updates. It sends only the latest spectrum at most every 50 ms. It skips the update when 140 ms of audio is awaiting a browser receipt, when audio is being skipped, when the last TCP sample has unsent data or when smoothed TCP round trip reaches 55 ms. It never replays a backlog of graphics.

For the other presets the browser sends cumulative `ack:<sequence>` messages about every 80–100 ms and repeats the latest receipt on the heartbeat. The PC limits unacknowledged audio to 2,250 ms. When the next packet would exceed this limit, it skips packets until the outstanding audio falls to 150 ms or less. The PC also skips packets that waited more than 2,250 ms for dispatch. The player clears the old timeline on a sequence gap and buffers fresh audio. Each `ping:<id>` is matched to its own `pong:<id>` for round trip timing.

## Codecs

The mode names in the WebSocket handshake and saved reports are `music`, `ima`, `pcm`, `pcm24`, `flac`, `rtc` (128 kbps), `rtc256` and `rtc320`. The Music preset uses `flac`, while the Video and Smooth presets use the existing `music` mode for Adaptive Opus. This mode carries one 240-byte, 480-frame stereo Opus packet per message. A sequence break resets its decoder. Stereo IMA ADPCM uses 512-byte blocks with 505 sample frames in Video sync and 1,024-byte blocks with 1,017 sample frames otherwise. Both PCM modes are interleaved little-endian, using four or six bytes per stereo frame. Each FLAC message contains one independent 1,024-sample stereo frame. The server omits file metadata. The bundled decoder in `src/player/lossless.js` reads this fixed profile of [FLAC frames](https://www.rfc-editor.org/rfc/rfc9639.html#section-9) and checks the frame checksum. It needs no external downloads. The player fills a bounded floating-point stereo ring buffer, renders at the device sample rate and carries fractional sample phase between contiguous blocks. An interrupted audio clock invalidates its old timeline.

### Local Opus decoder

The browser loads `assets/opus.wasm` from the private PC link on the first Adaptive Opus connection. The compiled module is reused within the page, with a fresh decoder per connection. Its linear memory is fixed at 256 KiB. No third-party service, external browser library or additional port is needed. The [libopus licence](../assets/opus-LICENSE.txt) is included in the executable and linked in **Settings → Playback diagnostics**.

Normal builds use the included decoder. To rebuild it, run `bash tools/build-opus.sh` with Clang, wasm-ld, WASI libc headers, curl and tar. The script downloads [libopus 1.6.1](https://www.opus-codec.org/downloads/), verifies the published SHA-256 and compiles the fixed-point decoder. Set `WASI_SYSROOT` if the headers are outside `/usr/share/wasi-sysroot`. Rebuild the Rust binary after changing the decoder.
