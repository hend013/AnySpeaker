# AnySpeaker downloads

AnySpeaker currently supports **Linux only**. Choose a [Linux x86-64 download](../README.md#download-anyspeaker) for the computer playing the audio. Your phone only needs a browser. Connect both devices to the same trusted local network over Wi-Fi or Ethernet and scan the new QR code each time you open the app. Pairing and playback work without internet access.

## Requirements

The **ZIP, AppImage and Flatpak** run the same Rust executable with native GTK 3 widgets. The launcher keeps the desktop’s GTK settings and icon search order. Desktop appearance uses the standard settings portal with GNOME and GTK fallbacks. Each download includes GTK, fallback icons, GStreamer, audio codecs and plugins, the PulseAudio and PipeWire client libraries, `pactl`, `timeout`, `tar` and `gzip`. QR generation and network interface selection run inside the app.

- All formats need a Linux x86-64 desktop, X11 or Wayland, fonts, and a working PulseAudio service or PipeWire with `pipewire-pulse`. The first stream switches audio to AnySpeaker and the last stream restores the previous output.
- The [ZIP](GUIDE.md#linux-archive) and [AppImage](GUIDE.md#appimage) use the system’s glibc and loader, Bash and coreutils. The release build targets Ubuntu 24.04 (glibc 2.39) or compatible systems. The AppImage supports `--appimage-extract-and-run` without FUSE. Both offer optional direct PipeWire capture.
- [Flatpak](GUIDE.md#flatpak) requires Flatpak and the Freedesktop Platform. It uses the PulseAudio socket, including on PipeWire desktops. Media controls use a session bus rule for `org.mpris.MediaPlayer2.*`. The app has no direct PipeWire socket, home directory access or host command access.

The [playback guide](GUIDE.md) covers setup, [updates and removal](GUIDE.md#updates-and-removal) and [checking a download](GUIDE.md#check-a-download). The [firewall guide](FIREWALL.md#linux) covers TCP 8090 for pairing and Adaptive, plus optional UDP 8090 for WebRTC.

Desktop firewall setup in the ZIP and AppImage uses the host’s active UFW or firewalld and polkit authorisation. Flatpak offers manual instructions and copyable UFW commands. Only the archive includes the full desktop installer and separate per-device firewall helper. Installation, updates and removal leave firewall rules alone.

All formats ship the [desktop shortcuts](GUIDE.md#desktop-shortcuts) helper, icon and GNOME Shell extension. The AppImage uses its permanent file path. Flatpak exports its launcher on installation and offers a separate user-run host command to add shortcuts. Each format has a distinct desktop ID for window matching. Setup uses the configured XDG desktop folder and GNOME’s settings through GJS when available. Each helper records its own files and Dash pin, and shares the extension until the last registration is removed.

## Build from source

Install stable Rust, Python 3.9 or later for packaging, Node.js 22 or later for tests and the [GTK development dependencies](CONTRIBUTING.md#linux-gtk-checks). Run `cargo build --locked --release` in the repository root to build the app. The reference project in `portable/` does not supply any download.

### Linux packages

Use a clean x86-64 build host with the oldest glibc and CPU baseline you support. Building against a rolling distribution can make a download incompatible with older machines. The [release workflow](../.github/workflows/packages.yml) lists the Ubuntu 24.04 packages for the compiler, GStreamer plugins, client modules, GTK resources and package tools. Install the runtime packages on the **builder** even if the development headers are present.

**AppImage** uses `appstreamcli` and `curl`. The build downloads [appimagetool](https://github.com/AppImage/appimagetool/releases/tag/1.9.1) and the [type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) into `target/appimage-tools/` and verifies their pinned SHA-256 hashes on every build.

**Flatpak** uses `flatpak`, `ostree`, the Freedesktop runtime and SDK. Prepare a user installation before building the [single-file bundle](https://docs.flatpak.org/en/latest/single-file-bundles.html).

```bash
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08
python3 packaging/build.py all
python3 packaging/verify.py --all
bash tests/bundles.sh
```

The `all` target compiles the GTK app once and stages one runtime for every download. Each file in `dist/` has a SHA-256 checksum. For individual builds, use `linux` for both runnable archives, `appimage` or `flatpak`. The `source` target creates a separate source ZIP without build output, generated demo media or user data.

The runtime collector follows the executable’s and plugins’ shared library dependencies, copies selected GTK schemas and audio modules and includes native package notices from dpkg or pacman. Rebuild downloads when bundled dependencies need fixes. The launcher uses a private GStreamer registry and plugin directory. Host packages keep their own libraries.

On a newer development machine, you can set `ANYSPEAKER_RUNTIME_ROOT` to an absolute path to a prepared Ubuntu root filesystem containing Python, pkg-config and the same runtime dependencies. This requires Bubblewrap and unprivileged user namespaces. The collector mounts the root read-only without networking. The Rust executable must still be compatible with that root’s glibc, CPU and libraries.

## Checks before distribution

Run the [local checks](CONTRIBUTING.md#local-checks) and [GTK checks](CONTRIBUTING.md#linux-gtk-checks). Build and verify all the downloads using the commands above. The verifier checks the executable and each runtime file against the staging inventory in `target/release/anyspeaker-runtime.sha256`, inspects the Flatpak permissions and exercises the packaged launchers without system commands on `PATH`. The runtime check tests the tools, TLS support, all Opus bitrate settings and Adaptive encoders with a synthetic signal. The bundle test installs and upgrades the ZIP in a temporary home, starts the AppImage without FUSE, deploys the Flatpak offline and checks shortcut creation and removal across formats.

```bash
python3 packaging/build.py source
python3 packaging/verify.py
bash tests/firewall.sh
bash tests/install-linux.sh
bash tests/remote.sh
bash tests/desktop.sh
bash tests/desktop.sh --bundle
```

Extract the source ZIP and confirm both Cargo projects find their assets. The [desktop integration test](CONTRIBUTING.md#linux-gtk-checks) uses an isolated audio server. The `--bundle` variant tests the libraries, audio tools and plugins from the ZIP.

Test each package on a clean Linux desktop before publishing.

- Launch AnySpeaker and check the icon and QR link. Minimise it before pairing and again during playback. Restore it from the applications menu, desktop shortcut, tray or GNOME controls. Check that audio continues. On exit, the tray and top-bar icons should disappear while the Dash pin and Quick Settings shortcut remain.
- Check that **Share now playing information** starts on. With a compatible player open, check artwork, progress, seeking, pause and a track change on two devices. Switch sharing off and confirm that both devices clear the details while audio continues.
- On iPhone Safari and Android Chrome, lock and unlock the phone during **Video** playback. Check that audio continues while locked and the PC player stays in the same playback state. Check artwork changes and the Android media controls. Turn sharing off and check for the AnySpeaker name and icon. Stop the stream and confirm the phone releases the controls. Repeat with **Auto**.
- Check WebRTC and Adaptive audio with distinct left and right channels. Name a second WebRTC listener, move its browser and PC sliders in turn and check they stay in sync. Adjust the master with the PC volume keys, mute and unmute the PC, then drag the desktop master slider. Check that the system mixer and both browser hints follow along, each personal setting stays the same and the final level carries back to the PC after streaming. Stop the second stream. Check the first listener continues playing. Confirm the original sound output returns after the last listener leaves, after **Stop all** and after closing the app mid-stream. Reopen the app and pair again.
- Check that **Settings → Set up firewall…** shows the player page request status, interface, PC address, private subnet and port choices. Verify the QR screen shows a hint only when needed and a WebRTC timeout warning opens the same dialog. Verify cancellation leaves the firewall unchanged. Check the manual Flatpak options, TCP-only playback and the separate per-device helper.
- Verify the update offers the right package and test cancellation and uninstall confirmation.
- Review the third-party notices and verify the checksums.

## Publish a release

1. Set the same new version in both Cargo manifests and update both lockfiles. Review the [release notes](RELEASE.md) and run the checks above. After artwork changes, regenerate the PNG icon with `python3 tools/icons.py` using `rsvg-convert`.
2. Push to `main` and open [Build AnySpeaker downloads](https://github.com/hend013/AnySpeaker/actions/workflows/packages.yml). Select **Run workflow** on `main`. Leave the publish option unchecked to test all three Linux packages. Actions keeps the test downloads for seven days.
3. To release, enable publishing and run the workflow on `main`. Once the packages pass verification, the workflow creates a release tagged with the Cargo version prefixed by `v`. It uploads the runnable ZIP, the same files as a tar.gz for earlier updaters, AppImage, Flatpak and `SHA256SUMS.txt`. Existing releases are never overwritten.

The regular checks workflow builds the source ZIP separately and compares its contents with the checkout.

The [Releases page](https://github.com/hend013/AnySpeaker/releases) follows the repository’s visibility. People need access to a private repository to download its builds. GitHub also provides source archives for developers.
