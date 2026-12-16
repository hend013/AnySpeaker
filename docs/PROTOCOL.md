# Audio routing and playback protocol

## Linux routing

The archive, AppImage and Flatpak use the same temporary output. Flatpak sets `media.category=Manager` only for the `pactl` commands that manage audio routing. The recorder reads the temporary output’s monitor. If the audio server denies routing, AnySpeaker stops and cleans up the temporary output.

The first stream creates a temporary 48 kHz floating-point stereo output. By default it moves currently playing streams from the old default. With an application selected, the PC keeps its default output and moves only streams with matching application properties. The output watcher follows new streams from that application.

One monitor per capture backend supplies interleaved 48 kHz stereo float buffers to the GTK audio engine. Listeners with the same gain, EQ and codec settings share an encoder, a spectrum analyser and reference-counted encoded packets. IMA block size and WebRTC bitrate are part of the encoder settings. Changing one listener’s settings can split or merge a branch without reopening capture. Each listener has its own bounded queue, flow control, diagnostics consent and transport. The input to each encoder is also bounded so a slow branch cannot stall capture.

The final worker restores the old output and removes the temporary sink. Each one-shot pactl command has a 1.5 second deadline followed by a 250 ms grace period. If routing fails, hover over **Check PC audio** for details and check the default output in the PC mixer. The browser shows its stream’s spectrum before compression. The desktop shows the peak of each frequency band across active streams. The display can lead the sound by the buffered duration.

AnySpeaker owns `org.anyspeaker.Window` on the local session bus while the window exists. The GNOME extension watches that name and focuses the owner's window. Plasma discovers the StatusNotifierItem through its tray watcher and calls `Activate` to show the window. On Wayland it can first pass a single-use token through `ProvideXdgActivationToken`. These actions leave playback unchanged.

## Pairing and stream lifetime

Opening the private player page establishes an `anyspeaker-v3` WebSocket. The page sends `pair` and receives `paired:<token>` with a fresh 32-character hexadecimal token. The token lives in memory only. A separate WebSocket starts playback with `listen:<token>:<request>`, for example `listen:<token>:rtc256`. A page can own one stream at a time. Up to eight pages may stay connected. Older clients can still start a stream directly with a playback request and occupy one slot until it closes.

Opening the page pairs the device and waits for **Start Stream**. The button prepares audio in the tap handler, even if the pairing reply is still in flight. The player sends its first playback request once it has the pairing token.

For WebRTC, the player starts a short local silent WAV and attaches the incoming stream to the same audio element during negotiation. It also prepares a Web Audio context for Adaptive fallback. If the browser blocks the incoming track, the player keeps it ready for eight seconds so a second **Start Stream** tap can start audio on the same connection.

The server embeds the PC’s effective light or dark mode and accent in `data-scheme` and `data-accent` for the first render. After each successful pairing or rejoin, the player sends `appearance` once on the pairing socket. The PC replies with `appearance:light:#rrggbb` or `appearance:dark:#rrggbb` immediately and whenever either setting changes. Older players that send `theme` receive only `accent:#rrggbb` updates. Appearance messages do not start playback or count as heartbeats.

Each socket exchanges `ping:<id>` and `pong:<id>` heartbeats. A missing heartbeat for about nine seconds ends that connection. Losing the pairing socket invalidates the token and ends its stream. **Stop and stay paired** closes only the playback socket. A connected page can reuse its token to play again. An idle pairing does not hold the audio output.

For a live preset change the page sends `switch` on the pairing socket and waits for `switch:ready` before closing its old playback socket, worker or WebRTC peer. The PC keeps that page’s existing audio route for up to five seconds while the page starts a replacement with `resume:`. Repeated requests do not extend the deadline. The replacement takes over when capture starts, so an unanswered WebRTC offer leaves time for Adaptive fallback. The page sends `switch:cancel` if the user cancels. Desktop Stop, loss of the pairing and the deadline also release the hold. The PC acknowledges an idle page without acquiring an output.

A page can request a separate in-memory recovery ticket with `reconnect`. The PC replies `reconnect:<ticket>`. On unexpected pairing loss it keeps up to eight tickets with their names and personal levels. Each expires after 30 seconds. A foreground player can send `rejoin:<ticket>` on a new pairing socket. A successful rejoin consumes the ticket, returns a fresh `paired:<token>` and starts mixer acknowledgements at zero. The player then requests a new ticket. A retry that overtakes the old pairing’s close receives the busy response. An invalid ticket ends automatic recovery. A ticket cannot start playback directly. Disconnect and desktop Stop prevent automatic rejoin.

**Stop** or **Stop all** on the PC sends `stopped` and closes each stream with code 4001. Automatic retries prefix the playback request with `resume:` so the PC can reject a retry even if the player missed the stop message. Tapping **Start Stream** clears this restriction for that page only.

**Disconnect** on the PC selects one page by its session number. It revokes the pairing token and closes the pairing and playback sockets with code 4002 (`Disconnected on PC`). Either close cancels retries in the browser. **Reconnect and Resume** establishes a fresh pairing before starting playback. Legacy single-socket players receive the existing `stopped` signal and code 4001. The device list and peer addresses stay on the PC.

## WebRTC on a shared UDP socket

The first WebRTC peer binds the same private IPv4 address and port number as the HTTP server, using UDP. All WebRTC peers advertise that one host candidate and have distinct ICE credentials, DTLS sessions and SRTP keys. The UDP reader forwards incoming datagrams to bounded queues matching the signalling IP. The Rust WebRTC stack matches ICE credentials and the negotiated source address and port, including for multiple pages on one device. Outbound traffic is limited to that peer’s signalling IP. There is no external relay.

The browser requests `max-bundle` for the one audio track so that WebKit includes the BUNDLE group required by the Rust peer. The browser sends one answer when gathering finishes, 75 ms after finding a usable UDP host candidate, or after one second of gathering, whichever comes first. It includes matching host candidates delivered only by ICE events. On a fresh playback socket the player allows 1.8 seconds from the playback request for WebRTC to connect. An automatic switch to Adaptive uses the existing pairing and a new `resume:` request.

If the network check times out after the browser sends its answer, it sends the fixed message `rtc:timeout` on that WebRTC socket before switching to Adaptive. The GTK app can show a UDP warning for the next stream only if the same paired page resumes Adaptive from the same IPv4 address within five seconds. The PC reads the address from the connection. The marker carries no address or command and makes no firewall changes. A timeout alone cannot establish the cause. Stopping or replacing that stream clears the warning.

Some browsers advertise a `.local` mDNS name in place of their IP address. For these UDP host candidates the PC checks the advertised port at the private IPv4 address of the playback WebSocket. This lets the PC initiate ICE without resolving the name. The browser must still authenticate the connection with its own ICE credentials. When the first authenticated check already claims the controlling ICE role, the PC yields that role to the browser. The PC can still initiate checks when a browser waits for it.

An unanswered offer occupies a listener slot and remains cancellable. Only after ICE and DTLS connect does the worker take the audio route and start capture. GStreamer supplies each GTK stream with 10 ms stereo Opus frames at its chosen bitrate. Resync replaces just that peer. The last WebRTC peer releases UDP even if Adaptive listeners remain.

Auto starts with `rtc256`. During playback the browser can request `bitrate:128000` or `bitrate:256000` on that playback socket. The PC accepts at most one change per second and echoes the applied target. Fixed settings never request a change. Negotiation and encryption remain per listener. The GTK sender skips Opus packets delayed by more than 20 ms between capture of their final input block and dispatch.

## Browser media and volume controls

Device names and legacy volume requests use the pairing socket. Only active playback sockets can send media commands to the shared desktop player. These commands do not start playback, count as heartbeats or reopen a stopped stream.

| Pairing command | Reply | Behaviour |
| --- | --- | --- |
| `name:<text>` | `named:<display name>` | Set a single-line name up to 32 characters. An empty name restores the original numbered label and returns it to the page. |
| `mixer` | `mix:<ack>:<personal>:100` | Subscribe to this page’s personal level. The server sends a snapshot immediately and on changes, including while idle. |
| `level:<id>:<percent>` | `mix:<ack>:<personal>:100` | Set only the subscribed page’s personal level, including while idle. |
| `master:<id>:<percent>` | `mix:<ack>:<personal>:100` | Compatibility only. Acknowledge the request without adjusting any volume. |

On a fresh pairing, a page with a blank name sends `name:` to fill the field with its device label, such as `Device 2`. A successful rejoin preserves the original numbered label and any custom name, even though the new connection gets a fresh session number.

The bundled player starts at full gain without subscribing to `mixer` or sending volume requests. Listeners adjust playback on their receiving devices. For older clients, `level` accepts an integer percentage from 0 to 100. Each subscriber receives only its own setting. The final field stays at 100.

Volume edits require a `mixer` subscription and increasing positive 32-bit unsigned IDs per pairing. The acknowledgement starts at 0 and echoes the latest processed ID. The server ignores duplicate or older writes. The page ignores stale acknowledgements while a newer edit is pending.

The player sends `media:status` when streaming begins and every two seconds while the page is visible or the Android lock-screen controls are active. The server accepts `media:play`, `media:pause`, `media:play-pause`, `media:previous` and `media:next`. Replies start with `media:` followed by JSON with booleans `available`, `playing`, `paused`, `toggle`, `previous` and `next`, plus a nullable `error` string. The desktop chooses a running MPRIS player and checks capabilities locally. It never accepts a bus destination, arbitrary method or URL from the browser. Discovery and commands run on a separate worker with one pending request. Media errors leave capture and the WebSocket open.

The browser supplies the lock screen with the same track details and JPEG preview as the page. Without shared details it supplies the AnySpeaker name and icon. On Safari the player sets only Media Session metadata. Safari manages playback state so a system interruption cannot send pause or play commands to the computer. Android Chrome also plays a silent eight-second WAV on repeat during streaming to give the live audio a controllable media element. This clip is generated in the browser and uses no network bandwidth. Ending the stream releases the clip, metadata and media key handlers.

Before moving playback streams, AnySpeaker sets both channels of its temporary stereo output to unity (65,536 per channel) and unmutes it. A worker listens for changes with `pactl subscribe` and reapplies these settings by sink name. It polls while reconnecting and stops before the last listener’s output is restored. No level or mute setting is copied between the temporary output and the previous device. Each encoder applies only the personal gain before spectrum analysis and encoding. Personal volume defaults to 100% on pairing and bypasses gain processing at that level.

Older clients can send `volume:0` through `volume:100` on the active playback socket. Accepted levels are echoed and update only that device. The optional playback prefix `gain:`, as in `resume:gain:35:eq:video:music`, seeds an uninitialised level for clients without a mixer subscription. It cannot overwrite a subscribed level or a previous stream’s setting.

## Optional now-playing sharing

A page subscribes with `now` on its pairing socket. Sharing is on at launch and only the desktop can change it. The desktop polls MPRIS once for all streaming subscribers, about every 850 ms. It stops polling for details when sharing is off or no subscriber is streaming. Ordinary `media:` replies keep the same capability and state fields.

| Message | Meaning |
| --- | --- |
| `now:<json>` | The latest track snapshot, sent only on a subscribed streaming page’s pairing socket. |
| `cover:<id>:<base64>` | JPEG preview for the matching snapshot. Sent separately, once per track per stream. |
| `now:null` | Clear previously shown details, artwork and seeking. |
| `media:seek:<id>:<ms>` | Request an absolute position in milliseconds on the active playback socket. |

The snapshot contains an opaque 32-character hexadecimal `id`, optional `title`, `artist`, `album`, `source`, `positionMs` and `durationMs`, plus `playing`, `paused`, `rate` and `canSeek`. The browser estimates progress between updates using the playback rate and a monotonic clock. The desktop rechecks the selected player, its D-Bus owner, the track, duration and seek capability before calling MPRIS `SetPosition`. Unknown, stale and out-of-range seeks are ignored. D-Bus names, object paths, artwork locations and media URLs stay off the wire to browsers.

The PC can load a readable local file, an embedded image or a public HTTPS cover on port 443 supplied by MPRIS. It checks resolved addresses, pins them for TLS and skips redirects. Artwork is limited to PNG and JPEG up to 8 MiB and 4096 pixels per side. The re-encoded preview is at most 384 pixels per side and 48 KiB before base64 encoding. Downloads and decoding run separately from audio capture. A new track invalidates any late artwork. No new inbound port is used.

## Adaptive audio packets

On supported browsers a dedicated Web Worker owns the Adaptive playback socket, decodes the packets, sends cumulative receipts and transfers sample buffers to the page. Pairing, WebRTC and the Web Audio scheduler stay on the page. The Worker uses the same private link and WebSocket protocol. If startup fails, the page opens the socket directly. A Worker failure during playback follows the normal reconnect rules.

Receipts confirm delivery to the receiver. They can precede scheduling on the page. The page reports how many frames it has handled in batches of about 40 ms. When the Worker has more than 120 ms awaiting the page in Video sync or 240 ms in other modes, it pauses all receipts, including heartbeat repeats and replies to `ack?`. This lets the desktop's existing flow control bound the backlog. The Worker sends a cumulative receipt as soon as the outstanding amount returns within the limit.

The `anyspeaker-v3` WebSocket uses a 20-byte header for regular adaptive audio and a 24-byte header for Video sync. Fields are little-endian unsigned 32-bit values.

| Byte offset | Field |
| ---: | --- |
| 0 | Packet ready time in milliseconds from stream start, or PC first-sample time for Sync devices |
| 4 | Desktop dispatch delay in milliseconds |
| 8 | Sequence number, including skipped packets |
| 12 | Unacknowledged audio in milliseconds, including this packet |
| 16 | Sample frames skipped by the PC since the previous transmission |
| 20 | Video sync only. Age of the first audio sample at pull in milliseconds, or `0xffffffff` when unavailable |

**Sync devices** uses the 20-byte header with `sync:pcm` or `sync:eq:pcm`, optionally preceded by `gain:<percent>:`. The first word is the first sample’s timestamp on the PC’s shared monotonic clock. The player sends `clock:<id>` on its playback socket and receives `clock:<id>:<pc_ms>` on the same clock. Both timestamps wrap at 2³² ms. The browser uses the shortest recent round trip to align clocks, aims for 250 ms from capture, and applies local speaker trim. Reports use `preset_ms` and `target_ms` of 250. This is separate from Video sync.

Video sync prefixes the adaptive mode with `video:`. The optional `eq:` prefix goes before the buffer mode, as in `eq:video:music` or `resume:eq:video:music`. Reports retain the codec name and set `preset_ms` to 48. The browser sends cumulative ACKs about every 40 ms, more often if a backlog arrives in a burst. The desktop allows 260 ms of unacknowledged audio, resumes after congestion at 96 ms or less and skips packets delayed over 80 ms in dispatch. When acknowledgements hold up the stream, the desktop sends a single `ack?` request per stall. Unless receipts are paused, the browser responds with the latest received sequence immediately, even if its usual timer is throttled.

The GTK app queues audio before processing spectrum updates. It sends only the latest spectrum at most every 50 ms. It skips the update when 140 ms of audio is awaiting a browser receipt, when audio is being skipped, when the last TCP sample has unsent data or when smoothed TCP round trip reaches 55 ms. It never replays a backlog of graphics.

For the other presets the browser sends cumulative `ack:<sequence>` messages about every 80–100 ms and repeats the latest receipt on the heartbeat. The PC limits unacknowledged audio to 2,250 ms. When the next packet would exceed this limit, it skips packets until the outstanding audio falls to 150 ms or less. The PC also skips packets that waited more than 2,250 ms for dispatch. The player clears the old timeline on a sequence gap and buffers fresh audio. Each `ping:<id>` is matched to its own `pong:<id>` for round trip timing.

## Codecs

The mode names in the WebSocket handshake and saved reports are `music`, `ima`, `pcm`, `pcm24`, `flac`, `rtc` (128 kbps), `rtc256` and `rtc320`. The Music preset uses `flac`, while the Video and Smooth presets use the existing `music` mode for Adaptive Opus. This mode carries one 240-byte, 480-frame stereo Opus packet per message. A sequence break resets its decoder. Stereo IMA ADPCM uses 512-byte blocks with 505 sample frames in Video sync and 1,024-byte blocks with 1,017 sample frames otherwise. Both PCM modes are interleaved little-endian, using four or six bytes per stereo frame. Each FLAC message contains one independent 1,024-sample stereo frame. The server omits file metadata. The bundled decoder in `src/player/lossless.js` reads this fixed profile of [FLAC frames](https://www.rfc-editor.org/rfc/rfc9639.html#section-9) and checks the frame checksum. It needs no external downloads. The player fills a bounded floating-point stereo ring buffer, renders at the device sample rate and carries fractional sample phase between contiguous blocks. An interrupted audio clock invalidates its old timeline.

### Local Opus decoder

The browser loads `assets/opus.wasm` from the private PC link on the first Adaptive Opus connection. The compiled module is reused within the page, with a fresh decoder per connection. Its linear memory is fixed at 256 KiB. No third-party service, external browser library or additional port is needed. The [libopus licence](../assets/opus-LICENSE.txt) is included in the executable and linked in **Settings → Playback diagnostics**.

Normal builds use the included decoder. To rebuild it, run `bash tools/build-opus.sh` with Clang, wasm-ld, WASI libc headers, curl and tar. The script downloads [libopus 1.6.1](https://www.opus-codec.org/downloads/), verifies the published SHA-256 and compiles the fixed-point decoder. Set `WASI_SYSROOT` if the headers are outside `/usr/share/wasi-sysroot`. Rebuild the Rust binary after changing the decoder.
