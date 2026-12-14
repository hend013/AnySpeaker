# AnySpeaker downloads

Use the download for the computer playing the audio. Your phone only needs a browser. Open AnySpeaker, join the same trusted network on the phone, scan the private QR code and tap **Play**. A new launch creates a new link. Only one phone can listen at a time.

| Download | How to run it | Desktop audio during playback |
| --- | --- | --- |
| Windows x64 ZIP | Extract the entire folder and open **AnySpeaker.exe** on Windows 10 or 11 x64 with a stereo output and an OpenGL-capable driver. | [WASAPI loopback](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) mirrors the default speakers. |
| macOS universal ZIP | Move **AnySpeaker.app** to Applications on macOS 14.6 or later. The same app supports Apple silicon and Intel. Allow system audio recording and local network access when prompted. | A private [Core Audio tap](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps) mirrors playback. Use an output-only device such as the built-in speakers. |
| Linux x64 tar.gz | Extract and run `./anyspeaker`. For desktop integration, run `bash install.sh` from the same folder without sudo. | Switches to a private output and restores the previous device when you stop. |

The **Linux** download includes both options. Portable playback needs a glibc desktop with X11 or Wayland, OpenGL, coreutils, `pactl` and `parec`. Use PipeWire with PulseAudio compatibility or PulseAudio. Debian and Ubuntu supply the audio commands in `pulseaudio-utils`. The optional installer adds GNOME and KDE integration, PipeWire controls and Wi-Fi priority. See the [Linux build notes](GUIDE.md#build-and-tests) for GTK and GStreamer dependencies.

**For the source ZIP**, extract it first. Mac users can build the universal app using the instructions below. The source ZIP contains code and build tools, not a ready-to-run Mac application.

The portable builds use the same phone player, transports, per-launch link, single-listener checks, Stop command and diagnostics format as the GTK edition. Windows and macOS leave computer speakers audible and never change the default device or volume. Select a mono or stereo output before tapping Play. The Mac build rejects devices with a recording input to avoid microphone capture. The minimum version follows [CPAL’s loopback requirements](https://github.com/RustAudio/cpal). Hardware playback on Windows and macOS needs native testing.

### Connecting and stopping

**See FIREWALL.md** if pairing or WebRTC fails. TCP 8090 covers pairing and Adaptive playback. WebRTC also uses UDP 8090. The app and installers never change firewall settings or router configuration. Only pair on trusted networks. Keep the private link to yourself.

Click **Stop** on the desktop or phone before switching audio outputs. Close the desktop window to end access. Opt-in playback reports stay under the current user’s local app data folder on Windows, `~/Library/Application Support/anyspeaker` on Mac, or `$XDG_STATE_HOME/anyspeaker` on Linux (default `~/.local/state/anyspeaker`).

## Build from source

Install current stable Rust using [rustup](https://rustup.rs/), Python 3.9+ for packaging and Node.js 22+ for tests. Each archive in `dist/` has its own SHA-256 file. Python and Node are build tools. The portable desktop app embeds the web player and audio codecs.

### Mac

Install Xcode Command Line Tools and Rust on a Mac. Open Terminal in the extracted source folder and run

```bash
bash "Build for Mac.command"
```

The script adds both Rust targets and builds the Intel and Apple silicon binaries with the macOS 14.6 deployment target. It merges them with [lipo](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary), verifies both architectures, validates the property list, signs the bundle locally and creates the universal ZIP. Extract that ZIP to try the app. The identifier `app.anyspeaker.desktop` is a development default. Confirm the identifier before distributing a signed release.

### Windows

Install Rust for the x64 MSVC target and Visual Studio Build Tools with Desktop development with C++ and a Windows SDK. Use an x64 Developer PowerShell window in the source folder.

```powershell
python packaging/build.py windows
```

For a Linux cross-build with the Rust Windows GNU target, MinGW-w64 GCC, binutils and LLD installed, use `python3 packaging/build.py windows-gnu`. The GNU package uses LLD to resolve Windows imports. Native CI uses MSVC.

### Linux

On an x86-64 Linux build host, install a C compiler, pkg-config and the development files for GTK 3, libsoup 3, GStreamer 1.22 or newer and its base and bad plugin libraries. Build the single archive with

```bash
python3 packaging/build.py linux
```

To build only the portable executable for local use, run `cargo build --manifest-path portable/Cargo.toml --locked --release`. Linux builds depend on the host glibc version. Build on the oldest distribution you intend to support. Use `python3 packaging/build.py source` on any build host for a clean source ZIP.

## Checks before distribution

```bash
cargo test --manifest-path portable/Cargo.toml --release --locked
cargo clippy --manifest-path portable/Cargo.toml --release --locked --all-targets -- -D warnings
node tests/player.cjs
node tests/playout.cjs
```

On a Linux development machine with Chromium and the dependencies in GUIDE.md, also run

```bash
ANYSPEAKER_CHROME=$(command -v google-chrome-stable) cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact server::tests::browser_receives_webrtc_audio
bash tests/desktop.sh --portable
bash tests/desktop.sh
```

The manual GitHub Actions workflow in `.github/workflows/packages.yml` builds native test downloads on separate runners. It uploads workflow artifacts only when explicitly run. It does not create a public release. The portable and GTK manifests must have matching versions. Update both lockfiles when changing versions. Regenerate platform icons with `python3 packaging/icons.py` after changing the SVG. That step needs `rsvg-convert`.

For each target, extract the actual package on a clean machine. Check the app icon, launch and QR link, permissions, WebRTC and Adaptive audio using distinct left and right channels, second-listener rejection, Stop, a lost connection, closing mid-stream and the next launch. Check that local output is preserved or restored as described above. Test native firewall prompts and the TCP-only fallback on a trusted network. A cross-compile or a Wine launch cannot verify native audio or permission prompts.

These are development packages. Before public distribution, review third-party notices, [sign Windows binaries](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) before archiving, and use your Developer ID Application identity with `ANYSPEAKER_SIGN_IDENTITY` for macOS. [Notarize the Mac app](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), staple the ticket, rearchive and regenerate checksums after signing. No signing credentials are embedded.
