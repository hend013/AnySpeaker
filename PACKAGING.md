# AnySpeaker downloads

Start with the [download links and uninstall instructions](README.md#download-anyspeaker). Install AnySpeaker only on the computer playing the audio. Connect the phone to the same trusted network and scan the new QR code each time you open the app.

## Requirements

- **Windows** — Windows 10 or 11 x64 with a stereo output and an OpenGL-capable driver. The installer creates a Start shortcut for your account and installs into `%LOCALAPPDATA%\Programs\AnySpeaker`. No administrator account is required.
- **Mac** — macOS 14.6 or later on Apple silicon or Intel. Open the DMG and drag the app to Applications. Select an output-only device such as the built-in speakers. Allow system audio capture and local network access when prompted.
- **Linux** — An x86-64 glibc desktop with X11 or Wayland, OpenGL, coreutils and PulseAudio or PipeWire with PulseAudio compatibility. Install `pactl` and `parec` if missing. Debian and Ubuntu provide them in `pulseaudio-utils`. Extract the whole archive before using `bash install.sh`. It selects GTK when the [desktop dependencies](GUIDE.md#build-and-tests) are present, otherwise it installs the portable app. Use `./anyspeaker` to run directly.

Windows uses [WASAPI loopback](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) and macOS uses a private [Core Audio tap](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps). Both mirror playback without changing the computer output or volume. Select a mono or stereo device before tapping Play. The Mac build rejects devices with a recording input to avoid microphone capture. Linux moves sound to your phone and restores it when you stop.

## Connecting and stopping

**See FIREWALL.md** if pairing or WebRTC fails. TCP 8090 covers pairing and Adaptive playback. WebRTC also uses UDP 8090. The app and installers never change firewall settings or router configuration. Only pair on trusted networks. Keep the private link to yourself.

Click **Stop** on the desktop or phone before switching audio outputs. Close the desktop window to end access. Opt-in playback reports stay under the current user’s local app data folder on Windows, `~/Library/Application Support/anyspeaker` on Mac, or `$XDG_STATE_HOME/anyspeaker` on Linux (default `~/.local/state/anyspeaker`).

## Build from source

Install current stable Rust using [rustup](https://rustup.rs/), Python 3.9+ for packaging and Node.js 22+ for tests. Each package in `dist/` has a SHA-256 checksum. Run `python3 packaging/verify.py` on the build host to verify packages for the current version. Python and Node are build tools. The portable desktop app embeds the web player and audio codecs.

### Mac

Install Xcode Command Line Tools and Rust on a Mac. Open Terminal in the extracted source folder and run

```bash
bash "Build for Mac.command"
```

The script adds both Rust targets and builds the Intel and Apple silicon binaries with the macOS 14.6 deployment target. It merges them with [lipo](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary), verifies both architectures, validates the property list, signs the bundle locally and creates a universal DMG. The verifier mounts it read-only, checks both architectures, the signature and the Applications shortcut, then ejects it. The identifier `app.anyspeaker.desktop` is a development default. Confirm the identifier before distributing a signed release.

### Windows

Install Rust for the x64 MSVC target and Visual Studio Build Tools with Desktop development with C++ and a Windows SDK. Install [Inno Setup](https://jrsoftware.org/isdl.php) 6.3 or later. Use an x64 Developer PowerShell window in the source folder.

```powershell
python packaging/build.py windows
```

For a portable ZIP cross-built on Linux with the Rust Windows GNU target, MinGW-w64 GCC, binutils and LLD installed, use `python3 packaging/build.py windows-gnu`. The GNU package uses LLD to resolve Windows imports. Native CI uses MSVC and tests the real installer, upgrade and uninstaller in a clean Windows account.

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
bash tests/install-linux.sh
bash tests/desktop.sh --portable
bash tests/desktop.sh
```

## Publish a release

1. Set the same new version in both Cargo manifests and update both lockfiles. Review `packaging/release.md` and run the checks above. After artwork changes, regenerate platform icons with `python3 packaging/icons.py` using `rsvg-convert`.
2. Push to `main` and open [Build AnySpeaker downloads](https://github.com/hend013/AnySpeaker/actions/workflows/packages.yml). Select **Run workflow** on `main`. Leave **Publish** unchecked for test builds kept in Actions for seven days.
3. To release, check **Publish** and run the workflow. Only when all three native packages pass their checks does the workflow create a release for that commit, tagged with the Cargo version prefixed by `v`. It uploads three downloads and `SHA256SUMS.txt`. The README links automatically follow the latest release. Existing releases are never overwritten.

The [Releases page](https://github.com/hend013/AnySpeaker/releases) follows the repository’s visibility. People need access to a private repository to download its builds. GitHub also provides source archives for developers.

For each target, extract the actual package on a clean machine. Check the app icon, launch and QR link, permissions, WebRTC and Adaptive audio using distinct left and right channels, second-listener rejection, Stop, a lost connection, closing mid-stream and the next launch. Check that local output is preserved or restored as described above. Test native firewall prompts and the TCP-only fallback on a trusted network. A cross-compile or a Wine launch cannot verify native audio or permission prompts.

These are development packages. Before public distribution, review third-party notices, [sign Windows binaries](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) before archiving, and use your Developer ID Application identity with `ANYSPEAKER_SIGN_IDENTITY` for macOS. [Notarize the Mac app](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), staple the ticket, rearchive and regenerate checksums after signing. No signing credentials are embedded.
