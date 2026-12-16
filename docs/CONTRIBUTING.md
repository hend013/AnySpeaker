# Contributing to AnySpeaker

For a bug report, include the Linux distribution, desktop environment, installation method, receiving device model, browser, playback mode and steps that reproduce the problem. Describe whether the browser can open the page and whether desktop audio returns after Stop. If reporting stutter, a few timing readings from the player are usually enough. Remove pairing links, QR codes, identifying details and private addresses before posting.

## Project layout

All Linux downloads use the GTK executable built from the root Cargo manifest. The [playback guide](GUIDE.md) covers user controls and diagnostics. The [protocol reference](PROTOCOL.md) describes packet formats, acknowledgements, codecs and audio routing.

| Area | Where to start |
| --- | --- |
| Browser player | `src/player/index.html` and `style.css` define the page. `pairing.js` manages the page connection. `player.js` and `remote.js` handle playback and controls. `worker.js` and `packets.js` receive and decode Adaptive audio. `adaptive.js` and `playout.js` schedule it. `webrtc.js` handles WebRTC. |
| Shared Rust code | `src/player/mod.rs` embeds the player. `src/protocol.rs` defines commands, `src/flow.rs` handles packets and acknowledgements, and `src/report.rs` validates diagnostics. |
| Linux desktop | `src/main.rs` selects the LAN address and starts the private server. `src/ui.rs` renders the GTK window and QR code. `src/indicator.rs` handles the tray and `packaging/linux/gnome/` contains the GNOME extension. |
| Streaming | `src/session.rs` manages pairing and playback sockets, `src/rtc.rs` shares one UDP port across WebRTC peers, `src/session/` handles capture and diagnostics, `src/media/engine.rs` shares capture and encoders, `src/media.rs` assembles GStreamer pipelines and `src/route.rs` switches and restores the audio output. |
| Now playing | `src/remote.rs` reads MPRIS and validates seeks. `src/now.rs` manages one feed for all listeners. `src/cover.rs` and `src/artwork.rs` fetch and resize artwork. `src/player/now.js` displays it and `src/player/lockscreen.js` updates the browser’s Media Session. |
| Settings and network | `src/settings.rs` builds the menu and dialogs, `src/connection.rs` provides pairing help and `src/transport.rs` collects TCP and WebRTC measurements. |
| Updates | `src/release.rs` checks release metadata. `src/update.rs` selects and verifies the download. After audio restoration, `src/maintenance.rs` runs the embedded `src/maintenance.sh` for installed copies. |
| Tests | Rust tests live beside their modules. `tests/` holds browser, audio, firewall and installer checks. |
| Distribution | `packaging/` builds and verifies the Linux ZIP, compatibility tar.gz, AppImage, Flatpak and separate source ZIP. `src/runtime.rs` checks the packaged runtime. `tools/` rebuilds the PNG icon and Opus decoder. |

The separate Rust project in `portable/` serves as a reference implementation and test suite. Keep both Cargo versions and lockfiles in sync. When adding files, check that the [source package](PACKAGING.md#build-from-source) includes them.

## Local checks

Install stable Rust with Clippy and rustfmt, plus Node.js 22 or newer. Start with the [GTK checks](#linux-gtk-checks) for the app shipped to users. Run the browser checks from the repository root.

```sh
node tests/player.cjs
node tests/worker.cjs
node tests/playout.cjs
```

The [packaging guide](PACKAGING.md#checks-before-distribution) covers browser playback, installer checks and release builds.

Run `bash tests/firewall.sh` to check the [firewall helper](FIREWALL.md#linux) with mock commands. For a real ruleset test, run `bash tests/firewall-netns.sh` as an ordinary user on a host with `ip`, `nft`, `iptables` and unprivileged user namespaces. It creates a disposable network namespace and a dummy interface. It exits if `unshare` fails.

## Linux GTK checks

For a source build, install pkg-config and development files for GTK 3, Cairo, libsoup 3, GLib 2.72 or later and GStreamer 1.22 or later including the base and bad plugin libraries. For playback, provide PulseAudio or PipeWire with `pipewire-pulse`, `pactl`, GNU `timeout` and the GStreamer app, Opus, FLAC, ADPCM, spectrum, volume, equalizer, PipeWire and PulseAudio plugins. WebRTC uses str0m and Rust cryptography. The independent receiver in the Rust tests also needs GStreamer SDP, WebRTC, RTP, DTLS, SRTP and libnice.

The downloads include these client libraries, plugins and helpers, plus `tar` and `gzip` for installed updates. The app uses Rust for interface lookup and QR generation and GTK for error dialogs. Only the optional firewall helper needs `ip` during normal use.

Run these commands from the project directory with Rust and Node installed.

```bash
cargo fmt --check
cargo build --locked --release
cargo test --locked --release
cargo clippy --locked --release --all-targets -- -D warnings
target/release/anyspeaker --check-runtime
bash tests/signal.sh
bash tests/remote.sh
```

The media control test uses a private session bus and two mock MPRIS players. It checks partial metadata, player selection across pauses, SetPosition, stale tracks and privacy when sharing is off. The desktop integration test also sends media commands over a real WebSocket and checks that both active listeners can control playback. Check that the browser and desktop omit the volume sliders and still show playback and device controls. Check that the temporary output stays at 100% on both channels, recovers from external mute and volume edits, and preserves the original device’s volume, mute and balance after Stop. The portable test measures PCM peaks on both capture paths to detect double attenuation.

To install the local GTK build, run `bash install.sh` from the repository root as your desktop user. It uses `target/release/anyspeaker` and does not start the app.

Run `bash tests/install-linux.sh` to test updates and removal in a temporary home. To test the live release separately, run `cargo test --release --locked -- --ignored --exact update::tests::github_download`. This downloads, verifies and unpacks the latest Linux archive without installing it. Private releases require a signed-in GitHub CLI. In-app extraction uses `tar` with gzip support.

On a system with GNOME Shell and `dbus-run-session`, use `bash tests/gnome.sh` to check the Dash, Quick Settings and top-bar button for each launcher ID. It runs a headless Wayland shell with a private home, settings and session bus. Test launchers and a mock tray service stand in for the audio app.

The Rust tests include a pair of local WebRTC peers that negotiate ICE, send a left-only synthetic tone and verify 10 ms blocks and channel separation after decoding Opus at all three bitrate settings. This test uses the audiopanorama plugin. The browser simulations cover delayed delivery, missing capture time, clock interruptions, acknowledgements, RTT matching, WebRTC buffer adjustments, receiver reports, recovery from large backlogs, automatic fallback and cancellation. The signal tests use GStreamer, including capssetter, rawaudioparse and multifilesink, and the actual browser decoder. They check stereo separation and timing for the Opus decoder, compare FLAC against the original stereo samples and check that 24-bit low-order bits reach the Web Audio buffers at unity speed. These tests do not measure the latency or audibility of a physical speaker.

Open [the offline Web Audio test](../tests/webaudio.html) in a desktop browser to check for missing or overlapping samples at buffer boundaries at 44.1 and 48 kHz. It plays no audible sound.

Run `bash tests/desktop.sh` from a graphical desktop for integration tests. It requires dbus-run-session, PipeWire, pipewire-pulse and WirePlumber with the policy profile. The script creates a separate audio server and a loopback WebSocket on a temporary port. It exercises both capture paths with FLAC and a very quiet 24-bit test tone, a second listener, priority on and off, opt-in TCP measurements, suppressed graphics, delayed and partial acknowledgements, heartbeat expiry and routing cleanup. A simulated Plasma tray checks that the icon registers before pairing, presents the same window both idle and streaming, leaves the connection open on click and stays registered until exit. The desktop Stop button tests cover retry suppression and manual restart. Disconnect tests cover idle and streaming devices with matching names and addresses, expired tokens, uninterrupted playback for other listeners and restoration after the last stream closes. The test also sends a simulated browser report over a real WebSocket and checks consent, rate limiting and storage in a temporary state directory. The last case deliberately stalls a command, so a timeout warning for `isolated_test_output` is expected. Test inside the packaged sandbox as well when changing Flatpak routing.

For a local connection test, launch the desktop app with `ANYSPEAKER_TRACE_WEBRTC=1`. Standard error records when the PC creates an offer, whether the answer includes a matching UDP candidate, when the first authenticated UDP packet arrives and when secure media connects. The trace omits addresses, credentials and audio. It is off by default.

Set `ANYSPEAKER_CHROME` to a Chromium-based browser executable when running `bash tests/desktop.sh` for a real WebRTC test. A restricted browser profile checks that pairing leaves the PC output alone. A separate profile allows autoplay and opens eight players on loopback. Each page must wait for **Start Stream** and then receive audio. All eight pages check the same mock cover and track, follow a seek and song change and clear their details after the desktop disables sharing. The first page names itself. The test checks that the isolated output and all streams stay at 100%. The other seven listeners must keep receiving audio while the first changes presets, stops, rejoins and gets disconnected from the PC. The test also stalls one WebRTC handshake and checks that Adaptive starts with the same pairing and audio context. A separate case requires a tap on the incoming track and checks that playback continues on the original WebRTC connection.

The desktop script runs a separate test for light, dark and accent changes on a private D-Bus session. Set `ANYSPEAKER_TEST_PREVIEWS` to an existing directory to save example windows with a dummy QR code. To check the current desktop’s portal values without changing any settings, run `cargo test --release --locked -- --ignored --exact appearance::tests::live_desktop_portal --nocapture`.

### Stability and performance checks

Run the Adaptive comparison with a Chromium browser and the GStreamer plugins used by `tests/signal.sh`. On Linux with Google Chrome installed, use

```sh
ANYSPEAKER_CHROME=google-chrome-stable node tests/worker-bench.cjs > /tmp/anyspeaker-worker.json
```

The benchmark opens a disposable muted profile and serves the embedded player on loopback. It compares the main-thread fallback with the Web Worker. Set `ANYSPEAKER_BASELINE_PLAYER` to a trusted earlier checkout's `src/player` directory to compare that player instead. Add `--smoke` for a short functional check.

The full run alternates the order across three rounds of Video (Opus) and Music (FLAC). Each case measures about four seconds after 750 ms of warm-up, first under normal conditions and then with an 80 ms main-thread stall every 400 ms of audio. The loopback page enables cross-origin isolation for higher-resolution timing. The player works without it.

The JSON includes every run and a `summary` with medians across rounds. `mainUs` is mean main-thread callback time per audio packet, including Worker message handling and excluding the artificial stall. `ackP95Ms` is the 95th percentile of the time from the sender's socket write until a cumulative receipt covers the packet. `queueMs` averages queued audio sampled after each packet. `startupMs` measures from preset selection to scheduling the first audio block, including pairing. Gap counts and empty time are totals. These measurements exclude physical speaker latency and Wi-Fi. Callback time excludes Worker CPU and audio rendering.

Run `bash tests/signal.sh --bench` to measure the browser's IMA, FLAC and PCM24 decoders after the signal checks. To compare with a trusted local copy, use `bash tests/signal.sh --bench /path/to/previous/AnySpeaker`. This loads both copies' player code in Node, alternates their order and reports median process CPU time in milliseconds for each batch of packets, baseline first. It discards two warm-up runs and measures eleven more. Run on an otherwise idle machine with the same Node version. These measurements exclude network delivery, audio scheduling and speaker latency.

Run `node --expose-gc tests/soak.cjs` to simulate two hours per browser clock at 44.1 and 48 kHz. An optional final argument sets hours per clock, for example `node --expose-gc tests/soak.cjs 8`. The test exercises drift, sender timestamp rollover, queue limits and buffer reuse. Simulated time lets this run in CI.

Run `bash tests/desktop.sh --bench` on the same isolated desktop setup with `gst-launch-1.0` available. A stereo tone feeds 1, 2, 4 and 8 loopback Adaptive Opus receivers on Video sync. Each stage runs for five seconds by default. Use new file paths for reports. For example, run the first measurement before a change and the second on the same machine after it.

```bash
reports=$(mktemp -d)
export ANYSPEAKER_BENCH_SECONDS=15
ANYSPEAKER_BENCH_REPORT="$reports/before.json" bash tests/desktop.sh --bench
ANYSPEAKER_BENCH_BASELINE="$reports/before.json" \
  ANYSPEAKER_BENCH_REPORT="$reports/after.json" bash tests/desktop.sh --bench
```

CPU is a percentage of one core for the test process, including the loopback clients. The sound server and tone generator run separately. Peak RSS is the largest resident memory reading sampled during each stage. Timing readings measure capture age and desktop dispatch delay, excluding speaker latency. The check requires zero skipped frames and at least 95 packets per second per listener. With a baseline it also checks CPU, memory and 95th-percentile timing regressions. Compare repeated runs under similar load.

## Reference implementation checks

For code shared with `portable/`, also run the reference tests. They need pkg-config and GLib development files for GIO (`libglib2.0-dev` on Debian and Ubuntu).

```sh
cargo fmt --manifest-path portable/Cargo.toml --check
cargo clippy --manifest-path portable/Cargo.toml --locked --release --all-targets -- -D warnings
cargo test --manifest-path portable/Cargo.toml --locked --release
```

With `pacat` and `pw-record` installed, run `bash tests/desktop.sh --portable` to exercise routing and restoration in the reference app with and without the Flatpak app ID.

## Artwork

The [AnySpeaker wordmark](../assets/anyspeaker-wordmark.svg) uses Adwaita Sans Bold. The desktop and phone headers display the [transparent logo](../assets/anyspeaker-panel.svg) to the left of the wordmark, which remains accessible text. Keep the desktop spacing, typography, controls and spectrum consistent with `src/player/style.css`. Use the desktop accent for primary actions, switches, focus and the spectrum. Stop and Disconnect use the player’s warning colour.

The desktop shortcuts menu item uses the same transparent logo. The device outline follows the theme and the waveform stays orange. GNOME’s top bar and Quick Settings use the ivory version. The launcher and browser tab use the [square icon](../assets/anyspeaker.svg). After editing either SVG, run `python3 tools/icons.py` before rebuilding and installing. Standard builds use the included PNGs.

## Pull requests

Describe the change and the Linux distributions and package formats you tested. Distinguish a compile check from playback on a real device. Changes to the player or audio route should cover Stop, reconnect, a second listener and the original desktop output after disconnect. Keep pairing on the private LAN and firewall changes opt-in.
