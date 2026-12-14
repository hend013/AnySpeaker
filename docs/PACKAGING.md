# AnySpeaker downloads

Choose the [download for Windows, Mac or Linux](../README.md#download-anyspeaker) on the computer playing the audio. Your phone only needs a browser. Connect both devices to the same trusted local network over Wi-Fi or Ethernet and scan the new QR code each time you open the app. Pairing and playback work without internet access.

## Requirements

- **Windows** — Windows 10 or 11 x64 with a stereo output and an OpenGL-capable driver. The installer creates a Start shortcut for your account and installs into `%LOCALAPPDATA%\Programs\AnySpeaker`. No administrator account is required.
- **Mac** — macOS 14.6 or later on Apple silicon or Intel. Open the DMG and drag the app to Applications. Select an output-only device such as the built-in speakers. Allow system audio capture and local network access when prompted.
- **Linux archive and AppImage** — An x86-64 glibc desktop with X11 or Wayland, OpenGL, GLib with GIO, coreutils and PulseAudio or PipeWire with PulseAudio compatibility. Install `pactl` and `parec` if missing. Debian and Ubuntu provide them in `pulseaudio-utils`. The [AppImage](GUIDE.md#appimage) runs directly. For the archive, extract the whole folder before using `bash install.sh`. It selects GTK when the [desktop dependencies](CONTRIBUTING.md#linux-gtk-checks) are present, otherwise it installs the portable app.
- **[Linux Flatpak](GUIDE.md#flatpak)** — An x86-64 desktop with Flatpak, OpenGL and a PulseAudio-compatible audio server. The Freedesktop runtime includes the audio tools.

Windows uses [WASAPI loopback](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) and macOS uses a private [Core Audio tap](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps). Both mirror playback without changing the computer output or volume. Select a mono or stereo device before selecting Play. The Mac build rejects devices with a recording input to avoid microphone capture. On Linux, Flatpak mirrors playback. The archive and AppImage switch audio to the paired device and restore the previous output when you stop.

See the [playback guide](GUIDE.md) for setup, stopping and diagnostics. The [firewall guide](FIREWALL.md) explains optional access for TCP 8090 and WebRTC on UDP 8090.

## Build from source

For everyday development, build only the desktop app you are working on. From the repository root, use `cargo build --locked --release` for integrated Linux or `cargo build --manifest-path portable/Cargo.toml --locked --release` for the portable app on the current platform. Run the packaging commands below when you need an installer or archive.

Run build commands from the repository root. Install current stable Rust using [rustup](https://rustup.rs/), Python 3.9+ for packaging and Node.js 22+ for tests. Each package in `dist/` has a SHA-256 checksum. Run `python3 packaging/verify.py` on the build host to verify packages for the current version. Python and Node are build tools. The portable desktop app embeds the web player and audio codecs.

### Mac

Install Xcode Command Line Tools and Rust on a Mac. Open Terminal in the extracted source folder and run

```bash
bash packaging/macos/build.command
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

The Linux archive includes the portable app and the GTK app for desktops with the required libraries. Use `python3 packaging/build.py source` on any build host for a clean source ZIP.

The other two formats use the portable app. Build on the oldest glibc distribution you intend to support. The release workflow uses Ubuntu 24.04. Install the [portable build dependencies](CONTRIBUTING.md#local-checks) and `rsvg-convert` (Ubuntu package `librsvg2-bin`).

**AppImage** needs `appstreamcli` and, on the first build, `curl`. The build downloads [appimagetool](https://github.com/AppImage/appimagetool/releases/tag/1.9.1) and the [type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) into `target/appimage-tools/` and checks their pinned SHA-256 hashes on every build. It can build and verify without mounting FUSE.

```bash
python3 packaging/build.py appimage
```

**Flatpak** needs `flatpak`, `ostree` and the Freedesktop runtime and SDK. The following commands set up a user installation and create a [single-file bundle](https://docs.flatpak.org/en/latest/single-file-bundles.html). The executable is built on the host and must run against the selected runtime’s libraries.

```bash
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08
python3 packaging/build.py flatpak
python3 packaging/verify.py
```

The Flatpak uses [sandbox permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html) for networking, PulseAudio, Wayland, fallback X11 with IPC, graphics and two tray bus names. It requests no home directory or host command access. The app still binds to one private IPv4 address. Distribution through Flathub would be a separate submission.

## Checks before distribution

Run the [local checks](CONTRIBUTING.md#local-checks) for the portable app and the [GTK checks](CONTRIBUTING.md#linux-gtk-checks) on Linux. Build the source ZIP and the package for your platform, then run `python3 packaging/verify.py`. Extract the source ZIP and confirm both builds find their assets.

On a Linux development machine with Chromium and the [GTK dependencies](CONTRIBUTING.md#linux-gtk-checks), also run

```bash
ANYSPEAKER_CHROME=$(command -v google-chrome-stable) cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact server::tests::browser_receives_webrtc_audio
bash tests/firewall.sh
bash tests/install-linux.sh
bash tests/desktop.sh --portable
bash tests/desktop.sh
```

## Publish a release

1. Set the same new version in both Cargo manifests and update both lockfiles. Review the [release notes](RELEASE.md) and run the checks above. After artwork changes, regenerate platform icons with `python3 tools/icons.py` using `rsvg-convert`.
2. Push to `main` and open [Build AnySpeaker downloads](https://github.com/hend013/AnySpeaker/actions/workflows/packages.yml). Select **Run workflow** on `main`. For a test build, select one platform or **all** and leave **Publish** unchecked. Actions keeps test downloads for seven days.
3. To release, check **Publish** and run the workflow. After all three platforms pass their checks, the workflow creates a release tagged with the Cargo version prefixed by `v`. It uploads the Windows installer, Mac disk image, Linux archive, AppImage, Flatpak and `SHA256SUMS.txt`. Existing releases are never overwritten.

Publishing always builds all three platforms, regardless of the test selection. The workflow reuses compiled dependencies where available and runs the shared browser checks once. The regular checks workflow builds and verifies the source ZIP separately.

The [Releases page](https://github.com/hend013/AnySpeaker/releases) follows the repository’s visibility. People need access to a private repository to download its builds. GitHub also provides source archives for developers.

For each target, extract the actual package on a clean machine. Check the app icon, launch and QR link. Minimise AnySpeaker before pairing and again during playback. Click its tray or menu bar icon each time and verify the same window regains focus, audio continues and the icon disappears on exit. Check permissions, WebRTC and Adaptive audio using distinct left and right channels, second-listener rejection, Stop, a lost connection, closing mid-stream and the next launch. Check that local output is preserved or restored as described above. Test native firewall prompts and the TCP-only fallback on a trusted network. A cross-compile or a Wine launch cannot verify native audio or permission prompts.

These are development packages. Before public distribution, review third-party notices, [sign Windows binaries](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) before archiving, and use your Developer ID Application identity with `ANYSPEAKER_SIGN_IDENTITY` for macOS. [Notarize the Mac app](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), staple the ticket, rearchive and regenerate checksums after signing. No signing credentials are embedded.
