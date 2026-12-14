# Contributing to AnySpeaker

For a bug report, include the Linux distribution, desktop environment, installation method, receiving device model, browser, playback mode and steps that reproduce the problem. Describe whether the browser can open the page and whether desktop audio returns after Stop. If reporting stutter, a few timing readings from the player are usually enough. Remove pairing links, QR codes, identifying details and private addresses before posting.

## Project layout

The [playback guide](GUIDE.md) covers user controls and diagnostics. The [protocol reference](PROTOCOL.md) describes packet formats, acknowledgements, codecs and audio routing.

| Area | Where to start |
| --- | --- |
| Browser player | `src/player/index.html` and `style.css` define the page. `player.js` handles controls and the connection. `adaptive.js`, `playout.js` and `webrtc.js` handle playback. |
| Shared Rust code | `src/player/mod.rs` embeds the player in both apps. `src/protocol.rs` defines commands, `src/flow.rs` handles packets and acknowledgements, and `src/report.rs` validates diagnostics. Both Linux builds use `src/route.rs` to restore audio. |
| Desktop icons | Both Linux apps use `src/indicator.rs` and the GNOME extension in `packaging/linux/gnome/`. The portable app handles native tray events in `portable/src/tray.rs` and Wayland activation in `portable/src/wayland.rs`. |
| Linux GTK | `src/main.rs` starts the UI and private server. `src/session.rs` manages the listener, `src/session/` handles capture and diagnostics, and `src/media.rs` drives GStreamer. |
| Shared desktop features | `src/connection.rs` provides local pairing help, `src/transport.rs` collects TCP and WebRTC measurements, `src/release.rs` checks release metadata and `src/maintenance.rs` manages both installed Linux builds. |
| Portable settings | `portable/src/settings.rs` drives desktop dialogs, `update.rs` checks downloads and `network.rs` handles socket priority and statistics. |
| GTK settings | `src/settings.rs` builds the menu and wizard. `src/update.rs` checks GitHub and verifies the download. After audio restoration, the embedded `src/maintenance.sh` runs the installer or uninstaller. |
| Portable desktop | `portable/src/server.rs` handles pairing and `server/session.rs` handles streaming. `capture.rs`, `audio.rs` and `rtc.rs` handle system audio, codecs and WebRTC. |
| Tests | Rust tests live beside their modules. `tests/` holds browser, audio, firewall and installer checks. |
| Distribution | `packaging/` builds and verifies the archive, AppImage, Flatpak and source ZIP. `packaging/linux/` contains the desktop files, GNOME extension and firewall helper. `tools/` rebuilds the PNG icon and Opus decoder. |

Keep the two Cargo versions in sync. The GTK build uses `target/` and the portable build uses `portable/target/`. When adding files, check that the [source package](PACKAGING.md#build-from-source) includes them.

## Local checks

Install stable Rust with Clippy and rustfmt, plus Node.js 22 or newer. The portable Linux build also needs pkg-config and the GLib development files for GIO (`libglib2.0-dev` on Debian and Ubuntu). From the repository root, run

```sh
cargo fmt --manifest-path portable/Cargo.toml --check
cargo clippy --manifest-path portable/Cargo.toml --locked --release --all-targets -- -D warnings
cargo test --manifest-path portable/Cargo.toml --locked --release
node tests/player.cjs
node tests/playout.cjs
```

The [packaging guide](PACKAGING.md#checks-before-distribution) covers browser playback, installer checks and release builds.

Run `bash tests/firewall.sh` to check the [firewall helper](FIREWALL.md#linux) with mock commands. For a real ruleset test, run `bash tests/firewall-netns.sh` as an ordinary user on a host with `ip`, `nft`, `iptables` and unprivileged user namespaces. It creates a disposable network namespace and a dummy interface. It exits if `unshare` fails.

## Linux GTK checks

The GTK build uses GTK 3, Cairo, libsoup 3, PipeWire with pipewire-pulse, GStreamer 1.22 or later with app, SDP, WebRTC, Opus, FLAC (flacenc), ADPCM, spectrum, volume, equalizer-10bands, PipeWire, PulseAudio and libnice plugins, plus GLib 2.72 or later, pactl, GNU timeout, ip, qrencode and zenity. No Python runtime is used by the app.

Run these commands from the project directory with Rust and Node installed. For GStreamer 1.18–1.21, add `--no-default-features` to the Cargo commands to build without WebRTC media priority. If your WebRTC backend cannot restrict the interface and UDP port, use Adaptive playback.

```bash
cargo fmt --check
cargo build --locked --release
cargo test --locked --release
cargo clippy --locked --release --all-targets -- -D warnings
bash tests/signal.sh
```

To install the local GTK build, run `bash install.sh` from the repository root as your desktop user. It uses `target/release/anyspeaker` and does not start the app.

Run `bash tests/install-linux.sh` to test updates and removal in a temporary home. To test the live release separately, run `cargo test --release --locked -- --ignored --exact update::tests::github_download`. This downloads, verifies and unpacks the latest Linux archive without installing it. Private releases require a signed-in GitHub CLI. In-app extraction uses `tar` with gzip support.

The Rust tests include a pair of local WebRTC peers that negotiate ICE, send a left-only synthetic tone and verify 10 ms blocks and channel separation after decoding Opus at all three bitrate settings. This test uses the audiopanorama plugin. The browser simulations cover delayed delivery, missing capture time, clock interruptions, acknowledgements, RTT matching, WebRTC buffer adjustments, receiver reports, recovery from large backlogs, automatic fallback and cancellation. The signal tests use GStreamer, including capssetter, rawaudioparse and multifilesink, and the actual browser decoder. They check stereo separation and timing for the Opus decoder, compare FLAC against the original stereo samples and check that 24-bit low-order bits reach the Web Audio buffers at unity speed. These tests do not measure the latency or audibility of a physical speaker.

Open [the offline Web Audio test](../tests/webaudio.html) in a desktop browser to check for missing or overlapping samples at buffer boundaries at 44.1 and 48 kHz. It plays no audible sound.

Run `bash tests/desktop.sh --portable` with `pacat` and `pw-record` installed to check that a running stream moves to AnySpeaker and returns on Stop and disconnect. The test runs both with and without the Flatpak app ID. Test inside the packaged sandbox as well when changing Flatpak routing.

Run `bash tests/desktop.sh` from a graphical desktop to run the additional integration test. It requires dbus-run-session, PipeWire, pipewire-pulse and WirePlumber with the policy profile. The script creates a separate audio server and a loopback WebSocket on a temporary port. It exercises both capture paths with FLAC and a very quiet 24-bit test tone, a second listener, priority on and off, opt-in TCP measurements, suppressed graphics, delayed and partial acknowledgements, heartbeat expiry and routing cleanup. A simulated Plasma tray checks that the icon registers before pairing, presents the same window both idle and streaming, leaves the connection open on click and stays registered until exit. The desktop Stop button tests cover retry suppression and manual restart. The test also sends a simulated browser report over a real WebSocket and checks consent, rate limiting and storage in a temporary state directory. The last case deliberately stalls a command, so a timeout warning for `isolated_test_output` is expected.

## Artwork

The [AnySpeaker wordmark](../assets/anyspeaker-wordmark.svg) uses Adwaita Sans Bold. The app renders the name as text for accessibility. To update the [square icon](../assets/anyspeaker.svg), edit its SVG and run `python3 tools/icons.py` before rebuilding and installing. Standard builds use the included PNG.

## Pull requests

Describe the change and the Linux distributions and package formats you tested. Distinguish a compile check from playback on a real device. Changes to the player or audio route should cover Stop, reconnect, a second listener and the original desktop output after disconnect. Keep pairing on the private LAN and firewall changes opt-in.
