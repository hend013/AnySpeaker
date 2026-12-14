# AnySpeaker playback guide

For a first connection, follow the [quick start](README.md#quick-start). The phone controls and playback settings below apply across platforms. The desktop controls, audio routing and installation steps describe Linux with GTK. See [platform notes](PACKAGING.md) for the other builds.

## Linux

Download the [Linux x64 archive](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz), extract it and run **install.sh** in the extracted folder. If your file manager opens it as text, open a terminal in that folder and run `bash install.sh`. Use your desktop account without sudo. The app opens automatically after installation. Scan the QR code and tap **Play**.

The installer chooses the integrated GTK app when its dependencies are available. Otherwise it installs the portable app with the same launcher. Both use the phone player described below. For a one-off session, run `./anyspeaker` directly without installing.

### Desktop installation and removal

Find **AnySpeaker** in the applications menu. The GTK app includes GNOME and KDE integration, PipeWire controls and Wi-Fi priority. On GNOME, sign out and back in once after first installing it to load the top bar button.

To update, quit AnySpeaker and run the new installer. Use `bash install.sh --no-start` to keep it closed. In a source checkout, `bash install.sh` installs the existing GTK build from `target/release/anyspeaker` without starting it. The installed app lives at `~/.local/bin/anyspeaker`.

To uninstall, quit the app, open **Uninstall AnySpeaker** and confirm. You can also run `~/.local/bin/anyspeaker-uninstall` or `bash uninstall.sh` in the extracted folder. You can delete the download at any time. For installations older than 1.12, run the new installer once to add the uninstaller. It removes the installed app, launchers, icons and GNOME extension while preserving modified files and saved diagnostics. [Firewall exceptions](FIREWALL.md) remain under your control.

When upgrading, the installer replaces recognised older launchers and carries over the GNOME button setting. It leaves customised legacy files in place. If the new diagnostics folder does not exist, the installer moves the previous folder to `$XDG_STATE_HOME/anyspeaker/`. If both folders exist, it keeps them separate.

## Stopping a stream from the desktop

Click **Stop** in the desktop window to end playback and restore your previous PC output. The window stays open and the private link still works. Tap **Play** on your phone to resume without scanning the QR code again.

You can also click the AnySpeaker panel icon to stop playback. It appears only while streaming, including when the window is minimised.

- **GNOME** shows the waveform icon and a stop square in the top bar. The installer adds a small per-user GNOME Shell extension on GNOME desktops. If the button is missing after signing back in, check that **AnySpeaker** is enabled in Extensions.
- **KDE Plasma** shows the waveform icon in the system tray. If it is hidden, open the tray's expanded view and set **AnySpeaker** to always show in the system tray settings. No extension is needed.

Use **−** to minimise the desktop window while audio keeps playing. The desktop pauses its animation until the window is restored. The phone can still display the spectrum. Use **×** in the title bar to stop any active stream and exit the app.

## Choosing playback settings

The desktop app starts with PipeWire’s PulseAudio compatibility layer on every launch. To try direct capture, stop playback, expand **Advanced capture** in the desktop window and tick **Direct PipeWire capture**. Untick it to switch back. Changes apply the next time you tap **Play**.

The phone starts with **WebRTC · Opus** at **256 kbps** where supported. If WebRTC is unavailable, it switches to **Adaptive**, which defaults to **Music · Opus 192 kbps** and **Video sync**. Keep the player page in the foreground while listening. Mobile operating systems can slow down browser timers or suspend audio in the background. During Adaptive playback the player shows a warning if two consecutive 100 ms timer callbacks run at least 200 ms late. The warning clears after five seconds without further sustained delays.

The page and WebSocket use the existing TCP port 8090. WebRTC uses UDP 8090 on the same private IPv4 address. No firewall or router changes are made. Only use this on trusted networks. The page and adaptive stream use unencrypted HTTP and WebSocket. Keep the private link to yourself.

### Watching singers or spoken video

Start with WebRTC and the default desktop capture setting. Both WebRTC and Adaptive Music use 10 ms stereo packets. To compare them, stop playback, choose **Adaptive** and keep **Video sync** selected. Video sync starts with a small queue and holds a little more audio when delivery becomes uneven. It drops stale audio after a long stall so the sound can catch up to the picture. If you hear gaps and uninterrupted music matters more, try **Balanced** or **Smooth**.

For a quick check, open [the sync test](tests/sync.html) on the PC while streaming. Click **Start sync check**. If the tick follows the dot crossing the line, advance the tick until they match. This estimates the offset by ear. It only changes the test. For a video player that supports audio offsets, try advancing the audio by that amount and fine-tune it against the actual video. AnySpeaker captures desktop sound and has no access to the video's timestamps.

### Audio quality

On the phone, select **Transport**, choose **Audio** and tap **Play**. Changing the audio option during playback stops the stream. Tap **Play** to start with the new setting. All modes use stereo at 48 kHz. The data rates below exclude network overhead.

| Transport | Audio | Data rate | When to use it |
| --- | --- | ---: | --- |
| Adaptive | Music · Opus 192 kbps | 192 kbps | Default for Adaptive. Uses the same private WebSocket as other Adaptive codecs. |
| Adaptive | Compressed stereo | 389 kbps with Video sync, otherwise 387 kbps | IMA ADPCM. Also used automatically if the phone cannot load the Opus decoder. |
| Adaptive | Original · 16-bit PCM | 1.536 Mbps | Uncompressed 16-bit audio. |
| Adaptive | Lossless · 16-bit FLAC | Variable | Preserves the 16-bit samples sent by the PC. Usually uses less bandwidth than 16-bit PCM. Noisy audio can take slightly more. |
| Adaptive | 24-bit PCM | 2.304 Mbps | Uncompressed audio for sources with more than 16 bits of precision. Needs the most bandwidth. |
| WebRTC · Opus | Opus · 128, 256 or 320 kbps | Selected target | Defaults to 256 kbps for music. Lower it to reduce traffic or try 320 kbps on a stable network. |

**Speaker EQ · Clear vocals** is optional and starts off. Turn it on before tapping Play, or tap Play again after changing it during playback. The PC reduces low bass and gently emphasises the vocal range around 1.9–3.8 kHz, with a little extra headroom. It can sound quieter. The filter is applied before encoding on both transports. Leave it off for an unfiltered source or if your music app already applies EQ. The local speaker test tone bypasses this filter.

For 24-bit PCM the PC requests floating-point capture and packs the samples as signed 24-bit values. Higher bit depth cannot recover detail lost in the source. FLAC is lossless between the encoder and decoder. Playback can still change the samples through clock correction, resampling, volume adjustment and the phone's audio hardware.

### Adaptive buffering

| Buffer | Starting target | Behaviour |
| --- | ---: | --- |
| Video sync | 48 ms | Default for video. Briefly targets up to 96 ms after a gap or during repeated delays. Late audio may be skipped. |
| Fast | 65 ms | Prioritises low delay, with a target ceiling of 240 ms. |
| Balanced | 125 ms | Targets at least 170 ms when the page is hidden or timers slow down. Normally adapts up to 740 ms. A second severe stall within 45 seconds allows up to 2 seconds temporarily. |
| Smooth | 190 ms | Targets at least 270 ms during repeated delivery delays or when the page is hidden or timers slow down. Both conditions together raise the minimum to 350 ms. Can adapt up to 2 seconds on the first severe stall. |

Video sync schedules partial output buffers immediately so audio can play without waiting for the next packet. With a hidden page or throttled timers, it keeps at least 72 ms as its target. A delivery delay of 30 ms above the expected interval sets a 76 ms minimum for five seconds. Another distinct spike within ten seconds, or a spike while throttled, raises this to 96 ms for seven seconds. After conditions settle, the target returns towards 48 ms. Playback rate correction is limited to 0.6% in either direction.

Smooth looks for two separate delivery delays of at least 40 ms above the expected packet interval, between 250 ms and four seconds apart. It gradually builds extra audio by slowing playback by up to 0.6%. This increases latency and takes time. A sudden long stall can still empty the queue before the player can adapt.

The target describes queued audio. Total speaker delay also includes capture, transmission and device latency. Video sync uses output blocks of up to 512 frames and a 64 KiB stereo input buffer. Depth varies by the packet and rendering cadence. If adding a packet would push the queue past 125 ms, the player clears the backlog. The other presets use 1,024-frame output blocks and a 1 MiB input buffer. Their targets relax after 25 seconds without a new high. A pause where capture produces no samples can still cause a gap. The player discounts missing capture time when choosing the next target. If those samples arrive in a burst, the player adapts to the burst. When data is too old the player returns to recent audio. Stop and tap Play to start with a fresh target.

### WebRTC playback and recovery

The PC encodes low-delay stereo Opus at 48 kHz with 480 sample frames per packet. It passes the format information through immediately and starts sending fresh audio once WebRTC connects. This avoids a burst of old audio at startup. The selected bitrate is a target and can vary with the music. WebRTC and Video sync both request shorter capture intervals from the default capture source. No system audio settings are changed permanently.

Where the browser supports [jitterBufferTarget](https://developer.mozilla.org/en-US/docs/Web/API/RTCRtpReceiver/jitterBufferTarget), the phone requests one 10 ms frame of buffering to start. It checks for packet loss, discarded packets, at least 480 concealed samples after excluding reported silent concealment, or jitter above the current request. If the browser is already targeting at least another frame of buffering, the app leaves that extra margin to the browser. Otherwise, it increases the request by 10 ms up to 40 ms when needed. After two readings without a need for extra buffering, the app steps down by 10 ms. The browser chooses the actual delay. Other receivers keep their own buffering policy. The Adaptive buffer selector appears only in Adaptive mode.

The phone and PC exchange local connection candidates directly. The app uses no external signalling or relay service. A firewall or browser restriction can prevent the media connection. If setup fails or takes longer than eight seconds, the foreground player automatically switches to Adaptive. After a connection succeeds, a disconnection gets four seconds to resolve. A sustained disconnection, a failed connection or six seconds without incoming packets can trigger recovery. The player tries up to two reconnects before switching to Adaptive. It keeps the selected Adaptive audio and buffer settings, EQ and diagnostic sharing choice. Audio may briefly return to the PC while the new stream connects. **Stop** and **Cancel** end recovery.

A long network stall can leave the sound behind the picture even after delivery recovers. The browser may also raise its own target during a stall. When network timing settles, the player can catch up after one reading of at least 500 ms of actual buffering, or two consecutive readings of at least 250 ms. It uses the measured delay even if the browser has raised its target to match.

When the desktop visualiser goes from active to silent, the phone checks for a backlog immediately. A flat visualiser can also mean a quiet passage in the music. The player leaves healthy audio alone and only clears the queue if the receiver reports at least 250 ms buffered. The extra check runs locally at most once every 750 ms and leaves the diagnostic reporting interval unchanged.

Recovery reconnects the media on the same private socket, skipping old audio. This can cause a brief pause. The desktop keeps the same output and listener during recovery. Automatic resync requires active playback, a visible page and receiver statistics. It is limited to once per minute per connection. The regular recovery and fallback rules still apply if setup fails.

If the browser pauses audio, tap the playback control or **Resume audio**. You can switch back to WebRTC after stopping the stream.

## Live network readings

During Adaptive playback the desktop shows **TCP**, **Queue** and **Unsent** every half second. TCP is the smoothed round-trip time to the phone in milliseconds. Queue is the number of bytes waiting for transmission or acknowledgement by the receiving TCP stack. Unsent is the portion still waiting to go out. Hover over the readout for outstanding segments, retransmissions and whether the socket has a priority marking. These readings are local and available without sharing. They are hidden for WebRTC because its audio uses a different connection.

The PC samples its active audio socket approximately every 50 ms. A brief queue increase can be normal. Compare sustained increases with arrival delays and playback gaps on the phone. A network acknowledgement can arrive before the browser has processed the audio, so this queue and the phone’s playback buffer measure different things.

## Optional diagnostic reports

On the phone, open **Playback diagnostics** and turn on **Send diagnostics to this PC**. It starts off on every new page. You can change it before or during playback without interrupting audio. Your choice lasts for this page, including Stop, Play and automatic reconnects. Turning it off immediately stops new reports. The on-screen measurements still work.

The phone sends a small report about every two seconds during playback over the existing private WebSocket. The phone confirms when the PC saves a report. If you opt in partway through playback, reporting starts with fresh counters. No audio samples, names, device identifiers, addresses or pairing links are saved in the reports. There is no external reporting service. As with the player itself, use trusted Wi-Fi because the connection is unencrypted.

- **Adaptive** reports include the selected buffer, current target, queue depth, peak unacknowledged audio, sample rate, clock adjustment, capture and arrival intervals, dispatch and timer delays, late timer count, whether the page was hidden during the interval, interruptions, resets, skipped and discarded audio, empty time and underruns. The most recent new underrun in each interval includes the timing measurements for that event. Video sync also includes the latest capture age in `capture_age_ms` when available.
- **WebRTC** reports include received and lost packets, recent loss in parts per million, received audio bitrate, concealed samples and concealment events. Where available, they also include jitter, measured buffer delay, the browser’s target and estimated minimum, the app’s buffer request, discarded packets, silent concealed samples, page visibility, timer delay, media transport (UDP or TCP) and the selected ICE path’s round trip time. The first measurement establishes a baseline. Receivers without statistics may be unable to send these reports.
- Both include the interval and most recent WebSocket round trip time when available. The PC records the receipt time, elapsed sharing time, app version, codec, speaker EQ setting and capture mode. Missing measurements appear as `null`. Counts are changes over the reporting interval.

During WebRTC sharing, the PC adds an `rtp` section. It records whether the PC requested high priority, the number of media reconnects to clear stale audio, the length of the PC measurement interval, the number of packets entering WebRTC and the longest interval between them in microseconds. It also counts intervals below 5 ms and above 15 ms. The expected interval is 10 ms. The first PC interval can be longer than the phone interval while the receiver establishes its baseline. Network and scheduling delays can shift events into adjacent reports. Compare trends across several reports.

When sharing is enabled, Adaptive reports also include a PC-generated `tcp` section when Linux socket statistics are available. It contains the priority marking, sample count, peak TCP round trip, peak queued and unsent bytes, peak unacknowledged segments, new retransmissions, skipped visualiser updates and immediate receipt requests. Each interval starts fresh. The PC does not record addresses or packet contents. Turning off sharing clears the reporting counters and leaves the local display running.

After the first report, click **Open diagnostics folder** in the desktop window. Each line in `diagnostics.jsonl` is a separate JSON record. Files are stored in `$XDG_STATE_HOME/anyspeaker/` (normally `~/.local/state/anyspeaker/`). At 4 MiB the log rolls over to `diagnostics.previous.jsonl`, replacing the older copy. Switching off leaves previously sent reports on the PC. To clear them, switch off sharing and delete both files from this folder.

## If it stutters

Open **Playback diagnostics** on the phone. These measurements cover the current connection. **Recent underruns** shows the last five events, newest first. Each entry pairs the arrival interval with the PC capture interval, dispatch delay, browser timer delay, audio clock state and queue depth after the previous packet. Times are relative to the audio clock. Compare values in the same entry to investigate a specific gap.

- **Estimated PC to Web Audio** is shown for Video sync once packet timing and a network round trip are available. It adds the first sample’s age at capture pull, desktop dispatch time, half the latest RTT and the queue ahead of that sample. Network asymmetry, the browser, speaker output and the video player can all affect actual lip sync.
- **Unacknowledged audio** estimates how much audio the PC has sent without a receipt from the phone. It includes the acknowledgement interval and return trip, so it can exceed the network delay. **Skipped by PC** counts audio the desktop chose to skip to catch up.

- **PC capture** measures the longest interval between GStreamer packets pulled by the Rust worker. A long interval here can reflect capture, scheduling or backpressure. To compare capture paths, stop playback and change **Direct PipeWire capture** under **Advanced capture**. Keep the phone settings the same for both tests.
- **PC dispatch** measures how long packets waited for the desktop main loop before being passed to the WebSocket.
- **Phone** measures the longest interval between browser audio message callbacks. Large intervals here with short PC intervals point to network delivery or browser scheduling. Browser timer delays and interruptions give additional context. These are independent maxima and may occur at different times.
- **Scheduled** shows how much audio the browser had scheduled after the previous packet. The prior queue can be slightly larger because it includes samples waiting for the next output block. **Timer ticks** counts how many callbacks ran between audio packets. A positive count means the page was still running during part of the wait. Zero ticks alone cannot identify the cause. The event also records whether the page was hidden and whether timers were running late when the gap was detected.
- **Underruns** count times the player exhausted scheduled audio. Empty time estimates the total duration before playback resumed. Stale audio removed counts old content abandoned on interruptions and excessive backlogs. None of these values measures Wi-Fi packet loss. RTT is the round trip time for the control message.
- **WebRTC diagnostics** show the receiver’s recent loss percentage and buffer delay. Late arrivals can reduce the cumulative lost packet count. The displayed percentage has a floor of zero. Buffer delay and browser target use changes in the [WebRTC delay counters](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferdelay) divided by the samples emitted during that interval. The [minimum buffer estimate](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferminimumdelay) reflects how much buffering the browser considers necessary given the network conditions. Compare it with the measured delay and the app’s request. A long PC packet interval points to capture, encoding or scheduling on the desktop. Regular PC intervals alongside discarded packets or concealment on the phone point to delays further along the path. The media path and control socket can have different round trip times. Speaker output adds further delay.
- A flat spectrum can mean the application is pinned to another output. Choose **AnySpeaker** in the PC audio mixer. The speaker test plays a tone locally on the phone.

The **Request Wi-Fi priority** switch starts on. It requests DSCP CS4 on the private WebSocket and [Expedited Forwarding for WebRTC audio](https://www.rfc-editor.org/rfc/rfc8837.html#section-5) on the negotiated media connection. Untick it while idle to use normal priority. The network decides how to handle these markings. AnySpeaker leaves system Wi-Fi power saving, firewall rules and saved network profiles alone. To compare, stop the phone player, toggle the option and start again with the same buffer and similar network load.

## How it works

The desktop selects a temporary virtual output and moves currently playing streams from the old default. A missing heartbeat starts cleanup after about nine seconds. The desktop stays responsive and reserves the listener slot until cleanup finishes. Each pactl command has a 1.5 second deadline followed by a 250 ms grace period. If routing fails, hover over **Check PC audio** for details and check the default output in the PC mixer. Both visualisers show the same live spectrum measured before compression, so the display can lead the sound by the buffered duration.

During streaming the app owns `org.anyspeaker.Stream` on the local session bus. GNOME watches this name and Plasma discovers the StatusNotifierItem through its tray watcher. Both send the same `Activate` call to stop the stream. The PC sends `stopped` and closes the WebSocket with code 4001. Automatic retries prefix the requested mode with `resume:` so the PC can reject a retry even if the phone missed the stop message. A manual Play request clears this restriction.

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

The desktop queues audio before processing spectrum updates. It sends only the latest spectrum at most every 50 ms. It skips the update when 140 ms of audio is awaiting a browser receipt, when audio is being skipped, when the last TCP sample has unsent data or when smoothed TCP round trip reaches 55 ms. It never replays a backlog of graphics.

For the other presets the browser sends cumulative `ack:<sequence>` messages about every 80–100 ms and repeats the latest receipt on the heartbeat. The PC limits unacknowledged audio to 2,250 ms. When the next packet would exceed this limit, it skips packets until the outstanding audio falls to 150 ms or less. The PC also skips packets that waited more than 2,250 ms for dispatch. The phone clears the old timeline on a sequence gap and buffers fresh audio. Each `ping:<id>` is matched to its own `pong:<id>` for round trip timing.

The mode names in the WebSocket handshake and saved reports are `music`, `ima`, `pcm`, `pcm24`, `flac`, `rtc` (128 kbps), `rtc256` and `rtc320`. Music carries one 240-byte, 480-frame stereo Opus packet per message. A sequence break resets its decoder. Stereo IMA ADPCM uses 512-byte blocks with 505 sample frames in Video sync and 1,024-byte blocks with 1,017 sample frames otherwise. Both PCM modes are interleaved little-endian, using four or six bytes per stereo frame. Each FLAC message contains one independent 1,024-sample stereo frame. The server omits file metadata. The bundled decoder in `src/lossless.js` reads this fixed profile of [FLAC frames](https://www.rfc-editor.org/rfc/rfc9639.html#section-9) and checks the frame checksum. It needs no external downloads. The player fills a bounded floating-point stereo ring buffer, renders at the device sample rate and carries fractional sample phase between contiguous blocks. An interrupted audio clock invalidates its old timeline.

### Local Opus decoder

The browser loads `assets/opus.wasm` from the private PC link on the first Music connection. The compiled module is reused within the page, with a fresh decoder per connection. Its linear memory is fixed at 256 KiB. No third-party service, external browser library or additional port is needed. The [libopus licence](assets/opus-LICENSE.txt) is included in the executable and linked in Playback diagnostics.

Normal builds use the included decoder. To rebuild it, run `bash tools/build-opus.sh` with Clang, wasm-ld, WASI libc headers, curl and tar. The script downloads [libopus 1.6.1](https://www.opus-codec.org/downloads/), verifies the published SHA-256 and compiles the fixed-point decoder. Set `WASI_SYSROOT` if the headers are outside `/usr/share/wasi-sysroot`. Rebuild the Rust binary after changing the decoder.

## Artwork

The [AnySpeaker wordmark](assets/anyspeaker-wordmark.svg) uses Adwaita Sans Bold. The app renders the name as text for accessibility. To update the [square icon](assets/anyspeaker.svg), edit its SVG and run `python3 packaging/icons.py` before rebuilding and installing. Standard builds use the included PNG.

## Build and tests

The included x86_64 executable uses GTK 3, Cairo, libsoup 3, PipeWire with pipewire-pulse, GStreamer 1.22 or later with app, SDP, WebRTC, Opus, FLAC (flacenc), ADPCM, spectrum, volume, equalizer-10bands, PipeWire, PulseAudio and libnice plugins, plus GLib 2.72 or later, pactl, GNU timeout, ip, qrencode and zenity. No Python runtime is used by the app.

Run these commands from the project directory with Rust and Node installed. For GStreamer 1.18–1.21, add `--no-default-features` to the Cargo commands to build without WebRTC media priority. If your WebRTC backend cannot restrict the interface and UDP port, use Adaptive playback.

```bash
cargo build --locked --release
cargo test --locked --release
cargo clippy --locked --release --all-targets -- -D warnings
node tests/player.cjs
node tests/playout.cjs
bash tests/signal.sh
```

The Rust tests include a pair of local WebRTC peers that negotiate ICE, send a left-only synthetic tone and verify 10 ms blocks and channel separation after decoding Opus at all three bitrate settings. This test uses the audiopanorama plugin. The browser simulations cover delayed delivery, missing capture time, clock interruptions, acknowledgements, RTT matching, WebRTC buffer adjustments, receiver reports, recovery from large backlogs, automatic fallback and cancellation. The signal tests use GStreamer, including capssetter, rawaudioparse and multifilesink, and the actual phone decoder. They check stereo separation and timing for the Opus decoder, compare FLAC against the original stereo samples and check that 24-bit low-order bits reach the Web Audio buffers at unity speed. These tests do not measure the latency or audibility of a physical speaker.

Open [the offline Web Audio test](tests/webaudio.html) in a desktop browser to check for missing or overlapping samples at buffer boundaries at 44.1 and 48 kHz. It plays no audible sound.

Run `bash tests/desktop.sh` from a graphical desktop to run the additional integration test. It requires dbus-run-session, PipeWire, pipewire-pulse and WirePlumber with the policy profile. The script creates a separate audio server and a loopback WebSocket on a temporary port. It exercises both capture paths with FLAC and a very quiet 24-bit test tone, a second listener, priority on and off, opt-in TCP measurements, suppressed graphics, delayed and partial acknowledgements, heartbeat expiry and routing cleanup. A simulated Plasma tray checks registration, icon properties, activation, removal, retry suppression and manual restart. The test also sends a simulated phone report over a real WebSocket and checks consent, rate limiting and storage in a temporary state directory. The last case deliberately stalls a command, so a timeout warning for `isolated_test_output` is expected.

To uninstall, close the app and remove `~/.local/bin/anyspeaker`, the `anyspeaker.desktop` user launcher and its `anyspeaker.png` user icons. On GNOME remove **AnySpeaker** in Extensions or run `gnome-extensions uninstall anyspeaker@anyspeaker.local`.
