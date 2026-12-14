# AnySpeaker downloads

AnySpeaker currently supports **Linux only**. Choose a [Linux x86-64 download](../README.md#download-anyspeaker) for the computer playing the audio. Your phone only needs a browser. Connect both devices to the same trusted local network over Wi-Fi or Ethernet and scan the new QR code each time you open the app. Pairing and playback work without internet access.

## Requirements

- **Linux archive and AppImage** — An x86-64 glibc desktop with X11 or Wayland, OpenGL, GLib with GIO, coreutils and PulseAudio or PipeWire with PulseAudio compatibility. Install `pactl` and `parec` if missing. Debian and Ubuntu provide them in `pulseaudio-utils`. The [AppImage](GUIDE.md#appimage) runs directly. For the archive, extract the whole folder before using `bash install.sh`. It selects GTK when the [desktop dependencies](CONTRIBUTING.md#linux-gtk-checks) are present, otherwise it installs the portable app.
- **[Linux Flatpak](GUIDE.md#flatpak)** — An x86-64 desktop with Flatpak, OpenGL and a PulseAudio-compatible audio server. The Freedesktop runtime includes the audio tools.

All three formats switch audio to the paired device during playback and restore the previous output on Stop or disconnect.

For the portable archive and AppImage, install `curl` for optional update checks and `pw-record` for optional direct PipeWire capture. Flatpak uses its runtime’s curl and PulseAudio socket. Every format retains its own update and removal method as described in [Updates and removal](GUIDE.md#updates-and-removal).

See the [playback guide](GUIDE.md) for setup, stopping and diagnostics. The [firewall guide](FIREWALL.md) explains optional access for TCP 8090 and WebRTC on UDP 8090.

## Build from source

Run the commands below from the repository root on Linux. Install stable Rust with [rustup](https://rustup.rs/), Python 3.9 or later for packaging and Node.js 22 or later for tests.

For everyday development, build the desktop app you’re working on.

| Desktop app | Build command | Dependencies |
| --- | --- | --- |
| Integrated GTK | `cargo build --locked --release` | [GTK and GStreamer](CONTRIBUTING.md#linux-gtk-checks) |
| Portable | `cargo build --manifest-path portable/Cargo.toml --locked --release` | [GLib and GIO](CONTRIBUTING.md#local-checks) |

### Linux packages

Each package in `dist/` has a SHA-256 checksum. Run `python3 packaging/verify.py` on the build host to verify packages for the current version.

On an x86-64 Linux build host, install a C compiler, pkg-config and the development files for GTK 3, libsoup 3, GStreamer 1.22 or newer and its base and bad plugin libraries. Build the single archive with

```bash
python3 packaging/build.py linux
```

The Linux archive includes the portable app and the GTK app for desktops with the required libraries. Run `python3 packaging/build.py source` for a clean source ZIP.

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

Run the [local checks](CONTRIBUTING.md#local-checks) for the portable app and the [GTK checks](CONTRIBUTING.md#linux-gtk-checks) on Linux. Build the source ZIP and all three Linux packages, then run `python3 packaging/verify.py`. Extract the source ZIP and confirm both builds find their assets.

On a Linux development machine with Chromium and the [GTK dependencies](CONTRIBUTING.md#linux-gtk-checks), also run

```bash
ANYSPEAKER_CHROME=$(command -v google-chrome-stable) cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact server::tests::browser_receives_webrtc_audio
bash tests/firewall.sh
bash tests/install-linux.sh
bash tests/desktop.sh --portable
bash tests/desktop.sh
```

Test each package on a clean Linux desktop before publishing.

- Launch AnySpeaker and check the icon and QR link. Minimise it before pairing and again during playback. Use the tray icon or GNOME button to restore the same window. Check that audio continues and the icon disappears on exit.
- Check WebRTC and Adaptive audio with distinct left and right channels. Try a second listener. Confirm the original sound output returns after Stop, disconnect and closing the app mid-stream. Reopen the app and pair again.
- Check **Connection help**, TCP-only playback and the optional firewall helper on a trusted network. Verify the update offers the right package and test cancellation and uninstall confirmation.
- Review the third-party notices and verify the checksums.

## Publish a release

1. Set the same new version in both Cargo manifests and update both lockfiles. Review the [release notes](RELEASE.md) and run the checks above. After artwork changes, regenerate the PNG icon with `python3 tools/icons.py` using `rsvg-convert`.
2. Push to `main` and open [Build AnySpeaker downloads](https://github.com/hend013/AnySpeaker/actions/workflows/packages.yml). Select **Run workflow** on `main`. Leave the publish option unchecked to test all three Linux packages. Actions keeps the test downloads for seven days.
3. To release, enable publishing and run the workflow on `main`. Once the packages pass verification, the workflow creates a release tagged with the Cargo version prefixed by `v`. It uploads the Linux archive, AppImage, Flatpak and `SHA256SUMS.txt`. Existing releases are never overwritten.

The regular checks workflow builds the source ZIP separately and compares its contents with the checkout.

The [Releases page](https://github.com/hend013/AnySpeaker/releases) follows the repository’s visibility. People need access to a private repository to download its builds. GitHub also provides source archives for developers.
