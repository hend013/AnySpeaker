## What’s new in AnySpeaker 1.24.4

### Pairing and playback

- The QR code and **Copy private link** both include the full `http://` address. After updating, reopen AnySpeaker and scan the new code.
- Open **Settings → Set up firewall…** to check connection status and review local access for pairing and WebRTC. The QR screen shows a hint only when needed. Changes require confirmation on the PC.
- The **Desktop shortcuts** menu icon now has a transparent background. The launcher icon is unchanged.
- If WebRTC times out, the phone explains the switch to Adaptive. The desktop can identify matching UFW blocks and offer help.

- While streaming, drag the phone’s on-screen slider or tap **−** or **+** to change the PC’s **Master volume** for everyone. All players follow changes from the PC’s volume keys, sound settings and desktop master slider.
- The transparent AnySpeaker logo now sits beside the name in the desktop and phone headers. Its outline adapts to light and dark mode.
- WebRTC connects faster and waits for the device before switching the PC output or animating the waveform. If the network blocks WebRTC, Auto keeps the page paired and switches to Adaptive.
- Open a fresh QR link to start listening automatically. If the browser requires a gesture, tap **Play** once. You stay paired when sound is blocked or you choose **Stop Stream**.

### Now playing and lock screens

- Compare **Auto**, **Video**, **Music** and **Smooth** at a glance. Each preset shows a short description, even during playback.
- **Share now playing information** is on at launch. Every streaming device shows the current song or video, artist, album, artwork, player and progress when available. The visualiser continues beneath the artwork.
- Supported phones can show artwork on the lock screen, with the AnySpeaker icon as a fallback. Wait for audio to start before locking the phone.
- On iPhone, Safari manages playback so locking the screen won’t send a pause command to the PC. Use the browser page for PC controls. Chrome on Android also offers lock-screen controls.
- Drag the progress bar to seek for everyone when the player supports it. The PC can fetch online covers over HTTPS. To turn off sharing and seeking, open **Settings → Privacy** on your computer.

### Listening together

- See each paired page in **Connected devices** on the computer. Click **Disconnect** to remove one device without interrupting the others.
- Use your phone’s physical volume buttons to adjust just your phone. On the computer, each device’s slider still controls that listener alone.
- Give a device a name when pairing or edit it in the browser’s **Settings**. The name and personal volume stay with the page through **Stop Stream** and preset changes until it disconnects.

- AnySpeaker follows the computer’s light or dark style and accent colour. Buttons, settings and the waveform update while audio keeps playing.
- Each phone can use its own browser’s light or dark mode and accent colour. Browsers without accent support follow the computer’s accent.

- Pair up to eight browser pages at once. Use **Add device** on the computer to show the QR code again while others listen.
- All devices can use WebRTC simultaneously on the same UDP port, with independent quality, EQ and personal volume settings. Each listener can also choose Adaptive.
- **Stop Stream** leaves the page paired until its connection closes. Tap **Play** to rejoin. Use **Stop all** on the computer to end every stream and restore PC audio.
- Use **Previous**, **Play/Pause** and **Next** from your phone to control a compatible Linux media player while the stream stays connected.

### Linux downloads

- ZIP, AppImage and Flatpak now run the same GTK 3 app with the same desktop controls, visualiser and GStreamer audio engine. The installer no longer switches apps based on which libraries are installed.
- Each download includes GTK, GStreamer plugins and codecs, the PipeWire client and audio routing tools. AnySpeaker finds your local network address and makes the QR code itself.
- ZIP and AppImage include direct PipeWire capture. Flatpak uses the PulseAudio socket and adds permission to talk to MPRIS media players.
- **Settings → Desktop shortcuts** adds launchers for your applications menu and desktop folder. On GNOME you can also open AnySpeaker from the Dash and Quick Settings. Sign out and back in once to load the extension. Opening the app again brings back your current window without interrupting playback.

## Choose a Linux package

Choose one x86-64 download for the computer playing the audio. You need a Linux desktop with PulseAudio or PipeWire with PulseAudio support. The ZIP and AppImage need glibc, Bash and GNU coreutils. Official builds use Ubuntu 24.04 as their baseline.

- **ZIP** — Extract **AnySpeaker-linux-x64.zip** into an empty folder. Run `./anyspeaker` there, or use `bash install.sh` without sudo for desktop integration.
- **AppImage** — Run `chmod +x AnySpeaker-linux-x64.AppImage` and open the file.
- **Flatpak** — Run `flatpak install --user ./AnySpeaker-linux-x64.flatpak` and open AnySpeaker from the applications menu. The first install may also download the Freedesktop runtime.

The **AnySpeaker-linux-x64.tar.gz** download has the same files as the ZIP and keeps existing download and update links working. GitHub’s source ZIP is for developers.

Connect your phone or tablet to the same trusted network as your computer, then open the QR link in your browser. Tap **Play** if prompted. The last listener to stop or disconnect returns sound to the computer.

Pairing, audio, playback controls and optional diagnostics stay on your local Wi-Fi or Ethernet network. Keep the link private.

## Remove AnySpeaker

Choose **Settings → Uninstall AnySpeaker** on your computer for removal options. If you used `install.sh`, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. If you only extracted the archive, delete the extracted folder.

If you added optional shortcuts for the AppImage or Flatpak, remove them in **Settings → Desktop shortcuts** first. Then delete the AppImage or use `flatpak uninstall --user io.github.hend013.AnySpeaker`. Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
