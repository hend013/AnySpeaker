## What’s new in AnySpeaker 1.25.0

Scan the new QR code after updating. Your phone will show **Paired successfully**. Check the computer name, name your device or try **Test speaker**, then tap **Start Stream** when you’re ready to move the sound.

### A matching desktop and browser player

- Both screens follow your computer’s light or dark mode and GNOME accent colour. Buttons and waveforms update while you listen. The AnySpeaker logo keeps its orange waveform.
- The desktop window is taller, with a larger QR code and **Copy Share Link** beside the pairing instructions. Find **Request Wi-Fi priority** under **Settings → Network**.
- See which devices are paired and which are playing. On your phone, **Stop Stream** lets you stay paired or disconnect. The computer restores its previous audio output when the last listener stops.

### Playback and volume

- Use your phone’s volume buttons to set your listening level. The shared and per-device sliders are gone. AnySpeaker keeps its temporary output at full volume and preserves the volume, balance and mute settings of your PC speakers.
- WebRTC waits for a connection before switching your audio output. If it cannot connect, **Auto** keeps your device paired and switches to Adaptive.
- On supported browsers, Adaptive receives and decodes audio in a background worker so a busy page can keep processing audio. Changing presets keeps the existing audio route open while the next stream connects.

### Dependency updates

Both Rust projects now use GLib 0.22.11, fixing [the GLib iterator issue reported by Dependabot](https://github.com/advisories/GHSA-wrw7-89jp-8q8g). This release also updates the GTK 3 and GStreamer bindings and the other direct Rust dependencies.

## Choose a Linux package

Choose one x86-64 download for the computer playing the audio. You need a Linux desktop with PulseAudio or PipeWire with PulseAudio support. The ZIP and AppImage need glibc, Bash and GNU coreutils. Official builds use Ubuntu 24.04 as their baseline.

- **ZIP** — Extract **AnySpeaker-linux-x64.zip** into an empty folder. Run `./anyspeaker` there, or use `bash install.sh` without sudo for desktop integration.
- **AppImage** — Run `chmod +x AnySpeaker-linux-x64.AppImage` and open the file.
- **Flatpak** — Run `flatpak install --user ./AnySpeaker-linux-x64.flatpak` and open AnySpeaker from the applications menu. The first install may also download the Freedesktop runtime.

The **AnySpeaker-linux-x64.tar.gz** download has the same files as the ZIP and keeps existing download and update links working. GitHub’s source ZIP is for developers.

Connect your phone or tablet to the same trusted network as your computer, then open the QR link in your browser. Tap **Start Stream** to listen. The last listener to stop or disconnect returns sound to the computer.

Pairing, audio, playback controls and optional diagnostics stay on your local Wi-Fi or Ethernet network. Keep the link private.

## Remove AnySpeaker

Choose **Settings → Uninstall AnySpeaker** on your computer for removal options. If you used `install.sh`, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. If you only extracted the archive, delete the extracted folder.

If you added optional shortcuts for the AppImage or Flatpak, remove them in **Settings → Desktop shortcuts** first. Then delete the AppImage or use `flatpak uninstall --user io.github.hend013.AnySpeaker`. Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
