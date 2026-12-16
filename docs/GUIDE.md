# AnySpeaker playback guide

## Quick start

Run AnySpeaker on your **Linux computer**. Listen on a phone, tablet or another device with speakers and a web browser.

1. Connect both devices to the same trusted local network over Wi-Fi or Ethernet. Open AnySpeaker on the computer playing the audio.
2. Scan the private QR code on your phone and open the link in a browser. When you see **Paired successfully**, check the computer name. You can edit **Device name** and tap **Test speaker** before listening.
3. Tap **Start Stream** to hear the computer’s audio. Playback presets and **Speaker EQ** appear when the stream starts.
4. To add another listener, select **Add device** on the computer. Scan the code and tap **Start Stream** on the new device. Up to eight browser pages can pair and stream at once. Each paired page uses one slot, even when idle.
5. Tap **Stop Stream**, then choose **Stop and stay paired** or **Stop and disconnect**. Tap **Start Stream** if you stayed paired, or **Reconnect and Resume** if you disconnected. Restarting the desktop app creates a new private link.

The QR code and **Copy Share Link** both include the full `http://` address. If a scanner opens a search instead of the player, paste the complete private link into the browser’s address bar. Opening the link leaves audio on its current output until you tap **Start Stream**. Keep the tab open to use the same pairing.

The computer shows how many devices are paired and streaming. It restores the previous audio output when the last stream ends. Each device buffers independently by default. For nearby speakers, try [Sync devices](#sync-devices). More listeners use more Wi-Fi bandwidth and processing power. Joining a session leaves the other listeners’ quality settings unchanged.

**Playback works without internet access.** Your computer sends audio directly to the browser. Pairing, audio, controls and optional diagnostics stay on your local network. While sharing now playing information, your computer may fetch online covers over HTTPS. The optional GitHub update check is separate from playback.

If pairing fails, see [Connecting a device](FIREWALL.md). For dropouts, start with [If it stutters](#if-it-stutters). For video, try the [sync check](sync.html) on your computer.

### Control playback from your phone

The **Media Player Controls** bar appears when you can play, pause, skip or seek through media on your computer. It stays visible when you pause a track you can resume. If playback stops or no controls are available, the entire bar disappears. Other computer audio keeps streaming. Shared artwork and track details appear in **Now playing** at the top of the page.

- **Previous**, **Play/Pause** and **Next** control the media player on your computer. Pausing leaves the stream connected, so other PC sounds can still come through. The central button follows changes you make on the computer.
- Use your phone’s physical volume buttons to adjust how loud it sounds.
- **Stop Stream** asks for confirmation. **Stop and stay paired** keeps your device name. **Stop and disconnect** clears the name and frees your device slot. Either choice stops only your stream. **Cancel** leaves playback running.

The media buttons work with Linux apps that expose [MPRIS controls](https://specifications.freedesktop.org/mpris/latest/Player_Interface.html). Start a track on the computer if the buttons are unavailable. AnySpeaker prefers a player that is already playing. If several are playing, pause the others to select the one you want. Some apps disable skipping for live streams or when there is no next track. **Stop Stream** works independently of these controls.

Everyone streaming can control the same media app. Pausing or skipping a track affects everyone. EQ, playback presets and diagnostic sharing apply only to your own stream. An idle page cannot send media commands. Keep the QR code and link private.

### Share now playing information

**Share now playing information** is on each time AnySpeaker starts. You can turn it off under **Settings → Privacy** on your computer before connecting a device or while listening.

- Everyone streaming sees available song or video details, including the title, artist, album, artwork, source application and playing or paused state. Long lines scroll in one direction and repeat unless you use reduced motion. Tap **Show more** to read the full details without scrolling text. **Show less** returns to the compact view. Each new track starts in the compact view.
- During playback, **Playing from** shows the computer name beside the live waveform. The waveform works even when track details are unavailable.
- The progress bar shows elapsed time and total duration when available. Drag or tap the bar to seek for **everyone**. The bar is read-only if the player cannot seek or does not identify the track. Live streams may have no duration.
- Switching sharing off clears the details and artwork and disables seeking. Confirming either stop option clears them on that device. An idle paired page receives no now-playing details. Media buttons still work while streaming.

**Check what you are sharing.** A browser can expose the title of a video, even when you are only listening to its audio. These details travel over the same local, unencrypted connection as the player controls. Use a trusted network. AnySpeaker keeps the details in memory and omits them from diagnostics.

The PC reads available PNG or JPEG artwork and sends a small preview to listeners. For online artwork it contacts the provider over HTTPS, which exposes your public IP address and the requested image to that provider. Listening devices receive the preview directly from your PC. If artwork is missing, blocked by Flatpak permissions or unavailable offline, the rest of the player still works.

### Listen with the screen locked

Open the QR link in a regular Safari tab on iPhone or Chrome tab on Android. Tap **Start Stream**. Wait until you hear audio, then lock the phone. Leave the tab open.

On supported phones, the lock screen can show the track title, artist, album and artwork. If the track has no cover, the AnySpeaker icon takes its place. With sharing off or no track available, the player uses the AnySpeaker name and icon. **Anyone who can see your lock screen may see song or video titles.** Turn off **Settings → Privacy → Share now playing information** on the computer to hide them on all listeners.

On iPhone, Safari manages background playback. AnySpeaker supplies the track details and artwork. Use the buttons in the browser to control the computer. In Chrome on Android, lock-screen controls can also change the track or pause it for everyone. If the PC player cannot pause, the Android pause button stops just your stream.

Your phone decides whether to show the controls and how long the browser can run in the background. If the audio cuts out, unlock the phone, return to the tab and tap **Start Stream** if needed. Keep the page visible if interruptions continue.

### Manage device volume

After pairing, the computer shows **Connected devices** in place of the QR code. Each row shows whether a device is paired or streaming. AnySpeaker fills in **Device name** on each page with a unique numbered name, such as **Device 2**, that matches the device list. Edit the name on the pairing page or in **Settings** while listening. Clear the field to restore the original numbered name.

The **AnySpeaker** output stays at **100% and unmuted** while streaming, even if your PC speakers were quiet or muted. If you use the PC volume keys or system sound settings to change the AnySpeaker output, it returns to 100% and unmutes. The source app’s own volume still affects the audio it sends.

Use the volume buttons on each phone or tablet to adjust it independently.

When the last listener stops, audio returns to your previous output with its volume, balance and mute settings intact. If you chose another output during playback, AnySpeaker respects that choice.

Device names survive **Stop and stay paired**, **Stop all**, preset changes and a successful [automatic reconnection](#reconnecting-after-a-wi-fi-change). Closing or reloading the page starts a new pairing next time. The name travels over the local connection to the PC. AnySpeaker keeps it in memory and leaves it out of diagnostics.

### Appearance

The desktop app follows your Linux light or dark style and accent colour. Changes apply to buttons, settings and the waveform while you listen. Text and thin lines use a contrasting shade when needed. The QR code stays black on white for scanning.

The browser player uses your PC’s light or dark mode and accent colour as soon as the page opens. If you change either setting in GNOME, paired pages update without interrupting playback. The logo keeps its orange waveform. The player respects your phone or tablet’s reduced motion and high contrast settings.

To check the stream format (48 kHz stereo), open **Settings → Advanced playback** on the phone.

### Desktop shortcuts

Open **Settings → Desktop shortcuts** on the computer. Choose the setup for your download.

| Download | Add shortcuts |
| --- | --- |
| ZIP or tar.gz | Choose **Install and restart**, or quit the extracted copy and run `bash install.sh` in its folder. In an installed copy, choose **Add shortcuts** to restore a shortcut you removed. |
| AppImage | Put the executable file somewhere permanent, open it and choose **Add shortcuts**. Repeat if you move or rename the file. You can also use `./AnySpeaker-linux-x64.AppImage --install-shortcuts`. |
| Flatpak | The applications menu entry comes with the installation. Choose **Show setup command**, copy it and run it in a desktop terminal if you want the extra shortcuts. This lets you install the shortcuts without granting the app access to your home directory. |

Find **AnySpeaker** in the applications menu on desktops that support Linux desktop entries. Setup also adds a launcher to your configured desktop folder if it exists. Some desktops hide files on the desktop or ask you to approve a launcher. You can pin the menu entry to your panel or taskbar where supported.

**GNOME** adds AnySpeaker to the Dash and installs an extension for Quick Settings and the top bar. Sign out and back in once after setting up or updating the extension. If the buttons are missing, enable **AnySpeaker** in Extensions. The extension targets GNOME Shell 45–51. If your Dash is locked or the pin is missing, right-click AnySpeaker in Applications and choose **Pin to Dash** or **Add to Favorites** where available.

The Dash pin and Quick Settings button work even when AnySpeaker is closed. The top-bar button appears while it is running. If several formats are installed, Quick Settings first looks for a running copy, then the installed ZIP, Flatpak and AppImage in that order.

Before deleting an AppImage, choose **Remove shortcuts** or use `--remove-shortcuts`. Before uninstalling a Flatpak, choose **Removal command** and run it in a terminal. The host commands for Flatpak setup and removal are also available here.

```bash
# Add the optional shortcuts
bash "$(flatpak info --show-location io.github.hend013.AnySpeaker)/files/share/anyspeaker/integrate.sh" install

# Remove them before uninstalling the Flatpak
bash "$(flatpak info --show-location io.github.hend013.AnySpeaker)/files/share/anyspeaker/integrate.sh" remove
```

### Bring the window back

Click the AnySpeaker waveform icon to restore the window and bring it to the front. It stays available while the app is open, even before pairing and after you stop playback. Clicking it leaves the current stream and private link alone.

- **GNOME** — Use the Dash, Quick Settings or top-bar button after [setting up shortcuts](#desktop-shortcuts).
- **KDE Plasma** — Open the system tray. If the icon is hidden, expand the tray and set **AnySpeaker** to always show.

## Desktop controls

Open the gear on your computer to manage now-playing privacy, check the capture method, open saved diagnostics, check for updates or uninstall. Click the version to open the project on GitHub. The QR code and private link hide when a page pairs. Use **Add device** to show them again without interrupting playback. At eight paired pages, disconnect one before adding another.

Open **Settings → Set up firewall…** to check whether the player page has been requested and review the PC address, interface and private subnet. The QR screen shows a hint if UFW may restrict access. If WebRTC times out, click the warning on the computer to open the same dialog. Only allow access on a network you trust. For a single phone or a Flatpak installation, see [Connecting a device](FIREWALL.md#linux).

If pairing is blocked, select TCP 8090 for the player page and Adaptive audio. If the page already opens but WebRTC stalls, select only UDP 8090. Choose **Allow access**, approve the desktop prompt and save the undo commands. Existing streams keep their current connection. To retry WebRTC, select **Auto** again on the phone. For TCP alone, choose **Video**.

**Settings → Network → Request Wi-Fi priority** starts on. Stop playback to change it. Capture and priority choices reset when you quit. See [Desktop network readings](#desktop-network-readings).

### Stream one application

1. Start audio in the app you want to hear and stop any current AnySpeaker streams.
2. On the computer, open **Settings → Advanced capture → Audio source**. Select the app and choose **Apply**.
3. Select **Start Stream** on the phone. Other apps keep playing on their existing outputs. AnySpeaker keeps its own output at 100% while the PC’s volume keys continue to control the local output.

The picker groups streams by application name, ID and program. Multiple tabs from one browser can belong to the same app. Playback follows matching streams when the app reopens. If the app has no active stream at startup, start audio in it before trying again. AnySpeaker will keep other audio local. Media keys and optional now-playing information still follow the desktop media player.

Stop playback to change the selection. **All applications** restores normal desktop capture and is the default on every launch.

### Low power on the PC

Turn on **Low power mode** under **Settings → Advanced capture** at any time. It reduces spectrum updates and Opus encoding effort. The sample rate and bitrate target stay the same. The phone has a separate low power switch for its own display.

### Connected devices

After the first page pairs, **Connected devices** appears on the PC. If the QR code is open, choose **Hide QR code** to return to the list. Each browser page has its own device number and status (**Paired** or **Streaming**). The PC also shows the local IP address when available. If two pages have the same name or address, use their device numbers to tell them apart.

Click **Disconnect** beside a device to end its pairing and any active stream. This frees its slot and leaves other devices playing. The computer restores its previous audio output when the last stream ends. **Stop** and **Stop all** keep pages paired.

After **Disconnect** on the computer or **Stop and disconnect** on your device, tap **Reconnect and Resume** to pair again using the same link. The page keeps your playback preset and speaker EQ while disconnected. If all device slots are in use, disconnect an unused device or close another player tab, then try again.

**Connection closed** means this page can no longer reconnect. Open AnySpeaker on the computer named on the screen and scan the QR code again. If the code is hidden, select **Add device**. Quitting the desktop app invalidates the link for everyone. Reopening it creates a new QR code.

### Updates and removal

Choose **Settings → Check for updates** to contact GitHub. Checks are manual and include no audio, pairing links or diagnostics. For a private repository, choose **Use GitHub CLI** if offered. This requires a previous `gh auth login` with an account that can access the project. Flatpak uses the browser for private releases.

You can keep listening while the app checks and downloads. In-app downloads are checked against the file size and SHA-256 checksum from GitHub. Choose **Settings → Uninstall AnySpeaker** for removal options. Saved diagnostics and firewall rules stay in place.

| Installation | Finish updating | Uninstall |
| --- | --- | --- |
| Installed with `install.sh` | Choose **Install and restart**. | Confirm **Uninstall** to remove the tracked files for your account. |
| Extracted ZIP or tar.gz | Choose **Save to Downloads and quit**, then extract the new ZIP into an empty folder. | Choose **Show folder and quit**, then delete the extracted folder. |
| AppImage | Choose **Save to Downloads and quit**, then replace the AppImage and make the new file executable. | Remove any [shortcuts](#desktop-shortcuts), choose **Show folder and quit**, then delete the AppImage. |
| Flatpak | Download the bundle in the browser, then [reinstall](#flatpak) using your software manager or terminal. | Remove any [extra shortcuts](#desktop-shortcuts), then uninstall in the software manager or copy the command from the dialog. |

After updating, scan the new QR code. If the check fails, you can still use the [release page](https://github.com/hend013/AnySpeaker/releases).

## Linux

Choose one x86-64 download from the [release assets](https://github.com/hend013/AnySpeaker/releases). Close any other copy before starting. The ZIP, AppImage and Flatpak all run the same GTK 3 app. It uses your desktop’s GTK settings for fonts and scaling and follows your [appearance preferences](#appearance).

Each package includes GTK, GStreamer and its audio plugins, the PipeWire client and the tools for switching outputs. Your desktop still provides the display, fonts and audio service. Use PulseAudio or PipeWire with `pipewire-pulse`. The ZIP and AppImage need a glibc Linux desktop with Bash and GNU coreutils. Official builds use Ubuntu 24.04 as their baseline. Flatpak supplies its own base runtime.

### AppImage

In the download folder, make the file executable and start it.

```bash
chmod +x AnySpeaker-linux-x64.AppImage
./AnySpeaker-linux-x64.AppImage
```

If FUSE is unavailable, use `./AnySpeaker-linux-x64.AppImage --appimage-extract-and-run`.

### Flatpak

With Flatpak installed, open the downloaded bundle in your software centre or use these commands.

```bash
flatpak install --user ./AnySpeaker-linux-x64.flatpak
flatpak run io.github.hend013.AnySpeaker
```

The first install may ask to download the Freedesktop runtime from Flathub. AnySpeaker itself comes from the downloaded bundle. Open it from the applications menu after installation.

Flatpak uses the PulseAudio socket for capture and routing. If your system blocks audio routing in the sandbox, AnySpeaker reports the error and stops. Try the ZIP or AppImage on these systems.

To update, close AnySpeaker and install the new bundle with `flatpak install --user --reinstall ./AnySpeaker-linux-x64.flatpak`. To remove it, run `flatpak uninstall --user io.github.hend013.AnySpeaker`.

### Linux archive

Download [AnySpeaker-linux-x64.zip](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.zip) and extract the whole archive into an empty folder. Keep `runtime/` beside `anyspeaker`. The [tar.gz download](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz) contains the same files. GitHub’s source ZIP is for developers.

Open a terminal in the extracted folder and choose how to run the app.

- **Try it without installing** — Run `./anyspeaker`. If the ZIP extractor dropped executable permissions, run `chmod +x anyspeaker runtime/bin/* runtime/libexec/*` first.
- **Install for your account** — Run `bash install.sh` without sudo. This copies the app and its runtime, adds [desktop shortcuts](#desktop-shortcuts) and the optional per-device firewall helper, then opens the app. Use `--no-desktop` to skip the desktop file, `--no-dash` to skip the GNOME pin or `--no-start` to leave the app closed. Combine the options as needed.

### Desktop installation and removal

Find **AnySpeaker** in the applications menu. See [Bring the window back](#bring-the-window-back) and [Updates and removal](#updates-and-removal).

To remove an installation made with `install.sh`, quit the app and run `~/.local/bin/anyspeaker-uninstall` or use `bash uninstall.sh` in the extracted folder. For installations older than 1.12, run the new installer once to add the uninstaller. It removes the app, bundled runtime, launcher, icons and GNOME extension while preserving modified files and saved diagnostics. [Firewall exceptions](FIREWALL.md) remain under your control.

Upgrades preserve your GNOME extension setting and leave removed desktop shortcuts and Dash pins off. Use `bash install.sh --desktop --dash` to add them back. The installer leaves customised legacy files in place. If the new diagnostics folder does not exist, the installer moves the previous folder to `$XDG_STATE_HOME/anyspeaker/`. If both folders exist, it keeps them separate.

### Check a download

If the app fails to start, run the matching command in a terminal. It checks the bundled tools and plugins and encodes a test signal without playing sound or opening a network connection.

| Download | Command |
| --- | --- |
| ZIP or tar.gz | `./anyspeaker --check-runtime` from the extracted folder |
| AppImage | `./AnySpeaker-linux-x64.AppImage --check-runtime` |
| Flatpak | `flatpak run io.github.hend013.AnySpeaker --check-runtime` |

### Stopping a stream from the desktop

Click **Stop** in the desktop window for one stream or **Stop all** for multiple streams. All Linux versions restore your previous output. The window stays open and the private link still works. Select **Start Stream** in the browser to resume without scanning the QR code again.

Use **−** to minimise the desktop window while audio keeps playing. The desktop pauses its animation until the window is restored. The browser can still display the spectrum. Use **×** in the title bar to stop any active stream and exit the app.

## Choosing playback settings

The paired page lets you test the speaker before you tap **Start Stream**. Playback presets and **Speaker EQ** appear when you start listening. Your phone may pause briefly when you switch presets. AnySpeaker keeps the audio off your PC speakers for up to five seconds while the new preset connects. If you’re the only listener and the switch times out, AnySpeaker restores your previous output. Tap **Cancel** to stop the switch and restore that output immediately. Presets leave your speaker EQ and diagnostics choices alone.

| Preset | When to choose it | Settings |
| --- | --- | --- |
| **Auto** | Start here for everyday listening with low delay. | WebRTC · Opus at 128–256 kbps. If WebRTC is unavailable, the player uses the Video settings. |
| **Video** | Voices sound out of sync with the picture. Late audio may skip to catch up. | Adaptive · Opus at 192 kbps · Video sync (48 ms) |
| **Music** | You want lossless stereo and have a strong Wi-Fi signal. | Adaptive · 16-bit FLAC · Balanced (125 ms) |
| **Smooth** | Audio cuts out and you can accept a little more delay. | Adaptive · Opus at 192 kbps · Smooth (190 ms) |

The player hides readings below the spectrum by default. In **Settings**, turn on **Show connection quality** to see them. Turning it off hides both the rating and the playback stats.

- **Show connection quality** gives a recent Good, Fair or Weak rating with a timing or packet-loss reading. It considers delays, gaps and skipped audio on Adaptive, and jitter, loss, discarded packets and round trip time on WebRTC. If receiver statistics are unavailable, it uses the control connection’s round trip time. The rating reflects playback conditions, including browser delays.
- **Show playback stats** appears under **Show connection quality**. It shows the WebRTC bitrate target or measured Adaptive data rate, network round trip time and, for Adaptive, queued audio and gaps. Turn it off to keep just the rating and its brief explanation.
- **Low power mode** slows the spectrum to about four updates per second on this device. It leaves audio quality unchanged.

Connection quality and low power mode start off. Enabling connection quality includes playback stats by default. The browser remembers your choices for this address when local storage is available. These switches work independently of diagnostic sharing.

All packages start with PulseAudio or PipeWire’s PulseAudio compatibility layer. To try direct capture on a PipeWire desktop with the ZIP or AppImage, stop playback and tick **Settings → Advanced capture → Direct PipeWire capture** on the computer. Untick it to switch back. Changes apply the next time you select **Start Stream**. In Flatpak this option stays disabled because the sandbox exposes only the PulseAudio socket.

Both WebRTC and Adaptive request a media playback session where the browser supports it. See [Listen with the screen locked](#listen-with-the-screen-locked) for background playback and lock-screen controls.

During Adaptive playback the player shows a warning if two consecutive 100 ms timer callbacks run at least 200 ms late. The warning clears after five seconds without further sustained delays.

The page and WebSocket use the existing TCP port 8090. WebRTC uses UDP 8090 on the same private IPv4 address. Playback makes no automatic firewall changes and needs no router port forwarding. Only use this on trusted networks. The page and adaptive stream use unencrypted HTTP and WebSocket. Keep the private link to yourself.

### Reconnecting after a Wi-Fi change

Keep the player visible if Wi-Fi drops. While streaming, the browser can retry a lost pairing for up to 20 seconds using a one-time ticket kept in memory. Your phone still needs to reach the same computer at the original address. The ticket expires 30 seconds after the PC detects a connection loss. It releases the audio output when the last stream ends.

Tap **Cancel** to stop retrying. A desktop stop or disconnect also prevents automatic playback. If automatic recovery times out or the ticket expires, tap **Reconnect and Resume** once Wi-Fi is back. If the page shows **Connection closed**, open AnySpeaker on the computer and scan the QR code again.

### Sync devices

When two nearby speakers sound like an echo, open **Settings → Advanced playback → Sync devices** on each phone or tablet. This selects Adaptive with 16-bit PCM and a shared 250 ms delay. Allow about 1.54 Mbps per device plus network overhead. A strong Wi-Fi signal helps. Use **Video** instead when matching sound to a picture matters most.

Each player compares its clock to the PC’s, schedules the same samples against PC timestamps and adjusts playback speed slightly to correct drift. Late audio can skip to keep the devices together. The player uses the browser’s output timing when available. Wireless speakers and device hardware can introduce delays the browser cannot measure.

If one device still sounds late, set **Timing adjustment** on that device to play earlier. Start with 10 ms and adjust by ear. You can move playback up to 100 ms in either direction. **Playback diagnostics** shows the clock sample’s round trip time and estimated scheduling error. Only listening can confirm alignment at the speakers. Turn off **Sync devices** to restore the previous settings, or choose a preset to leave sync mode.

### Watching singers or spoken video

Start with **Auto** and the default desktop capture setting. To compare Auto with Adaptive Opus, tap **Video** while listening. Both use 10 ms stereo packets. Video sync starts with a small queue and holds a little more audio when delivery becomes uneven. It drops stale audio after a long stall so the sound can catch up to the picture. If you hear gaps and uninterrupted music matters more, try **Balanced** or **Smooth**.

For a quick check, open [the sync test](sync.html) on the PC while streaming. Click **Start sync check**. If the tick follows the dot crossing the line, advance the tick until they match. This estimates the offset by ear. It only changes the test. For a video player that supports audio offsets, try advancing the audio by that amount and fine-tune it against the actual video. AnySpeaker captures desktop sound and has no access to the video's timestamps.

### Audio quality

On the phone, open **Settings → Advanced playback**. Under **Connection**, choose **WebRTC · Opus** to adjust **Audio quality**, or **Adaptive** to set **Audio format** and **Buffer**. If your choices differ from all four presets, no preset is selected during playback. Changing these settings while listening automatically restarts playback. All modes use stereo at 48 kHz. The data rates below exclude network overhead.

| Connection | Audio | Data rate | When to use it |
| --- | --- | ---: | --- |
| Adaptive | Opus · 192 kbps | 192 kbps | Default for Adaptive. Uses the same private WebSocket as other Adaptive codecs. |
| Adaptive | Compressed stereo | 389 kbps with Video sync, otherwise 387 kbps | IMA ADPCM. Also used automatically if the browser cannot load the Opus decoder. |
| Adaptive | Original · 16-bit PCM | 1.536 Mbps | Uncompressed 16-bit audio. |
| Adaptive | Lossless · 16-bit FLAC | Variable | Preserves the 16-bit samples sent by the PC. Usually uses less bandwidth than 16-bit PCM. Noisy audio can take slightly more. |
| Adaptive | 24-bit PCM | 2.304 Mbps | Uncompressed audio for sources with more than 16 bits of precision. Needs the most bandwidth. |
| WebRTC · Opus | Auto | 128–256 kbps | Adjusts the bitrate as conditions change. |
| WebRTC · Opus | Opus · 128, 256 or 320 kbps | Fixed target | Choose 128 kbps to reduce traffic or try 320 kbps on a stable network. |

**Speaker EQ · Clear vocals** is optional and starts off. Switching it on or off while listening automatically restarts playback. The PC reduces low bass and gently emphasises the vocal range around 1.9–3.8 kHz, with a little extra headroom. It can sound quieter. The filter is applied before encoding on both transports. Leave it off for an unfiltered source or if your music app already applies EQ. The local speaker test tone bypasses this filter.

For 24-bit PCM the PC requests floating-point capture and packs the samples as signed 24-bit values. Higher bit depth cannot recover detail lost in the source. FLAC is lossless between the encoder and decoder. Playback can still change the samples through clock correction, resampling, volume adjustment and your device’s audio hardware.

### Adaptive buffering

| Buffer | Starting target | Behaviour |
| --- | ---: | --- |
| Video sync | 48 ms | Default for video. Briefly targets up to 96 ms after a gap or during repeated delays. Late audio may be skipped. |
| Fast | 65 ms | Prioritises low delay, with a target ceiling of 240 ms. |
| Balanced | 125 ms | Targets at least 170 ms when the page is hidden or timers slow down. Normally adapts up to 740 ms. A second severe stall within 45 seconds allows up to 2 seconds temporarily. |
| Smooth | 190 ms | Targets at least 270 ms during repeated delivery delays or when the page is hidden or timers slow down. Both conditions together raise the minimum to 350 ms. Can adapt up to 2 seconds on the first severe stall. |

Video sync schedules partial output buffers immediately so audio can play without waiting for the next packet. With a hidden page or throttled timers, it keeps at least 72 ms as its target. A delivery delay of 30 ms above the expected interval sets a 76 ms minimum for five seconds. Another distinct spike within ten seconds, or a spike while throttled, raises this to 96 ms for seven seconds. After conditions settle, the target returns towards 48 ms. Playback rate correction is limited to 0.6% in either direction.

Smooth looks for two separate delivery delays of at least 40 ms above the expected packet interval, between 250 ms and four seconds apart. It gradually builds extra audio by slowing playback by up to 0.6%. This increases latency and takes time. A sudden long stall can still empty the queue before the player can adapt.

The target describes queued audio. Total speaker delay also includes capture, transmission and device latency. Video sync uses output blocks of up to 512 frames and a 64 KiB stereo input buffer. Depth varies by the packet and rendering cadence. If adding a packet would push the queue past 125 ms, the player clears the backlog. The other presets use 1,024-frame output blocks and a 1 MiB input buffer.

After an isolated delay, Fast and Balanced hold their raised target for 10 seconds and Smooth for 25 seconds. Similar delays within 30 seconds extend the hold to 30 seconds after the latest one. As delivery settles, the target falls by up to 10 ms per second. This lets the player recover from a single stall faster while retaining a reserve through repeated delays. A pause where capture produces no samples can still cause a gap. The player discounts missing capture time when choosing the next target. If those samples arrive in a burst, the player adapts to the burst. Select **Stop Stream** → **Stop and stay paired**, then **Start Stream** to start with a fresh target.

### WebRTC playback and recovery

**Auto** starts at 256 kbps. A severe burst of loss, jitter or discarded packets can lower the target to 128 kbps. Milder problems must persist for two readings. After six clear readings, normally about 12 seconds, the player requests 256 kbps again. These changes happen during playback and only affect this device. A hidden page or a very late timer pauses bitrate decisions. Selecting a fixed bitrate disables automatic changes.

When the first listener starts playback with WebRTC, the PC speakers keep playing until the secure media connection is ready. AnySpeaker then switches the output and starts the visualiser. Switching to WebRTC during playback keeps the existing output while it connects. The PC encodes fresh stereo Opus at 48 kHz with 480 sample frames per packet. The selected bitrate is a target and can vary with the music. The default capture source requests short intervals so listeners can share the same recording even when they choose different presets. No system audio settings are changed permanently.

Where the browser supports [jitterBufferTarget](https://developer.mozilla.org/en-US/docs/Web/API/RTCRtpReceiver/jitterBufferTarget), the player requests one 10 ms frame of buffering to start. It checks for packet loss, discarded packets, at least 480 concealed samples after excluding reported silent concealment, or jitter above the current request. If the browser is already targeting at least another frame of buffering, the app leaves that extra margin to the browser. Otherwise, it increases the request by 10 ms up to 40 ms when needed. After two readings without a need for extra buffering, the app steps down by 10 ms. The browser chooses the actual delay. Other receivers keep their own buffering policy. The Adaptive buffer selector appears only in Adaptive mode.

WebRTC listeners share one UDP socket on the computer. Each browser negotiates its own encrypted audio connection and can use any of the three Opus bitrates. The browser and PC exchange local connection candidates directly. The app uses no external signalling or relay service. A firewall or browser restriction can prevent the media connection. If WebRTC fails or takes more than 1.8 seconds from the playback request, a visible player switches to Adaptive automatically. The page stays paired and continues to show **Connecting…** during the switch. You can check the active connection in **Settings → Advanced playback**. After a timeout, the message there identifies which step stalled. **Show playback stats** also labels the current stream WebRTC or Adaptive.

After a connection succeeds, a disconnection gets four seconds to resolve. A sustained disconnection, a failed connection or six seconds without incoming packets can trigger recovery. The player tries up to two reconnects before switching to Adaptive. It keeps the selected Adaptive audio and buffer settings, EQ and diagnostic sharing choice. If you’re the only listener, audio may briefly return to the PC while the new stream connects. Confirm either stop option during playback or tap **Cancel** during a retry to end recovery.

A long network stall can leave the sound behind the picture even after delivery recovers. The browser may also raise its own target during a stall. When network timing settles, the player can catch up after one reading of at least 500 ms of actual buffering, or two consecutive readings of at least 250 ms. It uses the measured delay even if the browser has raised its target to match.

When the desktop visualiser goes from active to silent, the player checks for a backlog immediately. A flat visualiser can also mean a quiet passage in the music. The player leaves healthy audio alone and only clears the queue if the receiver reports at least 250 ms buffered. The extra check runs locally at most once every 750 ms and leaves the diagnostic reporting interval unchanged.

Recovery reconnects the media on the same private socket, skipping old audio. This can cause a brief pause. The desktop keeps the same output and listener during recovery. Automatic resync requires active playback, a visible page and receiver statistics. It is limited to once per minute per connection. The regular recovery and fallback rules still apply if setup fails.

If the browser blocks incoming audio after WebRTC connects, the player prompts you to tap **Start Stream** again. It keeps the stream ready for eight seconds so your tap can start the incoming audio directly. If you wait longer, the stream stops and the page stays paired.

When you return to the player after an interruption, AnySpeaker tries to restore sound. If the browser needs your permission, tap **Start Stream**. You stay paired as long as the connection is open. Returning to a stopped stream never restarts it automatically.

## Desktop network readings

With one active Adaptive stream, **TCP** shows the estimated round trip to the listener. **Queue** includes unsent bytes and bytes awaiting acknowledgement. **Unsent** shows just the bytes that have yet to leave the computer. Hover over the readings for unacknowledged segments and retransmissions. These readings stay local, work without diagnostic sharing and are hidden when the system cannot supply them or when WebRTC carries the audio.

The PC samples its active audio socket approximately every 50 ms. A brief queue increase can be normal. Compare sustained increases with arrival delays and playback gaps in the browser. A network acknowledgement can arrive before the browser has processed the audio, so this queue and the player’s buffer measure different things.

## Optional diagnostic reports

In the browser, open **Settings → Playback diagnostics** and turn on **Send diagnostics to this PC**. It starts off on every new page. You can change it before or during playback without interrupting audio. Your choice lasts for this page, even when you stop and restart the stream or reconnect automatically. Turning it off immediately stops new reports. The on-screen measurements still work.

The player sends a small report about every two seconds during playback over the existing private WebSocket. It confirms when the PC saves a report. If you opt in partway through playback, reporting starts with fresh counters. No audio samples, names, device identifiers, addresses or pairing links are saved in the reports. There is no external reporting service. As with the player itself, use trusted Wi-Fi because the connection is unencrypted.

- **Adaptive** reports include the selected buffer, current target, queue depth, peak unacknowledged audio, sample rate, clock adjustment, capture and arrival intervals, dispatch and timer delays, late timer count, whether the page was hidden during the interval, interruptions, resets, skipped and discarded audio, empty time and underruns. The most recent new underrun in each interval includes the timing measurements for that event. Video sync also includes the latest capture age in `capture_age_ms` when available.
- **WebRTC** reports include received and lost packets, recent loss in parts per million, received audio bitrate, concealed samples and concealment events. Where available, they also include jitter, measured buffer delay, the browser’s target and estimated minimum, the app’s buffer request, discarded packets, silent concealed samples, page visibility, timer delay, media transport (UDP or TCP) and the selected ICE path’s round trip time. The first measurement establishes a baseline. Receivers without statistics may be unable to send these reports.
- Both include the interval and most recent WebSocket round trip time when available. The PC records the receipt time, elapsed sharing time, app version, codec, speaker EQ setting and capture mode. Missing measurements appear as `null`. Counts are changes over the reporting interval.

The PC adds a `stages` section while sharing is on. Compare `capture_interval_max_us` (longest gap between raw input blocks), `encode_max_us` (time from the last contributing input block to an encoded packet) and `dispatch_max_us` (time waiting to send). These maxima are in microseconds and may describe different packets. `skipped_packets` counts drops observed in the listener queues and at dispatch. `bitrate_bps` shows the current WebRTC target when available. If all three times stay low while browser arrivals become uneven, compare the network and browser timer readings.

During WebRTC sharing, the desktop app adds an `rtp` section. It records whether the PC requested high priority, the number of media reconnects to clear stale audio, the length of the PC measurement interval, the number of packets entering WebRTC and the longest interval between them in microseconds. It also counts intervals below 5 ms and above 15 ms. The expected interval is 10 ms. The first PC interval can be longer than the browser interval while the receiver establishes its baseline. Network and scheduling delays can shift events into adjacent reports. Compare trends across several reports.

When sharing is enabled, Adaptive reports also include a PC-generated `tcp` section when socket statistics are available. It includes priority, sample count, peak round trip, peak queued and unsent bytes, peak unacknowledged segments, retransmissions, skipped visualiser updates and immediate receipt requests. Each interval starts fresh. The PC does not record addresses or packet contents. Turning off sharing clears the reporting counters and leaves the local display running.

After the first report, choose **Settings → Open diagnostics folder** in the desktop window. Each line in `diagnostics.jsonl` is a separate JSON record. At 4 MiB the log rolls over to `diagnostics.previous.jsonl`, replacing the older copy. Switching off leaves previously sent reports on the PC. To clear them, switch off sharing and delete both files from the appropriate folder.

| Installation | Diagnostics folder |
| --- | --- |
| Linux ZIP, tar.gz and AppImage | `$XDG_STATE_HOME/anyspeaker/`, normally `~/.local/state/anyspeaker/` |
| Flatpak | `~/.var/app/io.github.hend013.AnySpeaker/.local/state/anyspeaker/` |

## If it stutters

Open **Settings → Playback diagnostics** in the browser. These measurements cover the current connection. **Recent underruns** shows the last five events, newest first. Each entry highlights a timing clue, such as a long capture interval, delayed PC dispatch or a late browser timer. Compare it with the arrival interval, scheduled audio and queue depth in that entry. Several delays can overlap, so one clue alone cannot establish the cause. Times are relative to the audio clock.

- **Estimated PC to Web Audio** is shown for Video sync once packet timing and a network round trip are available. It adds the first sample’s age at capture pull, desktop dispatch time, half the latest RTT and the queue ahead of that sample. Network asymmetry, the browser, speaker output and the video player can all affect actual lip sync.
- **Unacknowledged audio** estimates how much audio the PC has sent without a receipt from the player. It includes the acknowledgement interval and return trip, so it can exceed the network delay. **Skipped by PC** counts audio the desktop chose to skip to catch up.

- **PC capture** measures the longest interval between audio packets from the desktop capture worker. A long interval here can reflect capture, scheduling or backpressure. If both capture methods are available, stop playback and change **Direct PipeWire capture** under **Advanced capture**. Keep the player settings the same for both tests.
- **PC dispatch** measures how long packets waited for the desktop main loop before being passed to the WebSocket.
- **Web Worker** means the browser receives and decodes Adaptive audio on a separate thread. **Longest wait for page** measures how long a decoded block waited for the page to handle it. A long wait can point to a busy page even when the computer receives prompt acknowledgements. This reading stays on the device. **Main thread** means the page is handling reception and decoding itself.
- **Browser** measures the longest interval between audio messages reaching the page. Large intervals here with short PC intervals point to network delivery or browser scheduling. Browser timer delays and interruptions give additional context. These are independent maxima and may occur at different times.
- **Scheduled** shows how much audio the browser had scheduled after the previous packet. The prior queue can be slightly larger because it includes samples waiting for the next output block. **Timer ticks** counts how many callbacks ran between audio packets. A positive count means the page was still running during part of the wait. Zero ticks alone cannot identify the cause. The event also records whether the page was hidden and whether timers were running late when the gap was detected.
- **Underruns** count times the player exhausted scheduled audio. Empty time estimates the total duration before playback resumed. Stale audio removed counts old content abandoned on interruptions and excessive backlogs. None of these values measures Wi-Fi packet loss. RTT is the round trip time for the control message.
- **WebRTC diagnostics** show the receiver’s recent loss percentage and buffer delay. Late arrivals can reduce the cumulative lost packet count. The displayed percentage has a floor of zero. Buffer delay and browser target use changes in the [WebRTC delay counters](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferdelay) divided by the samples emitted during that interval. The [minimum buffer estimate](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferminimumdelay) reflects how much buffering the browser considers necessary given the network conditions. Compare it with the measured delay and the app’s request. A long PC packet interval points to capture, encoding or scheduling on the desktop. Regular PC intervals alongside discarded packets or concealment in the browser point to delays further along the path. The media path and control socket can have different round trip times. Speaker output adds further delay.
- A flat spectrum can mean the application is pinned to another output. Choose **AnySpeaker** as the app’s output in the PC audio mixer. The speaker test plays a tone on the receiving device.

**Request Wi-Fi priority** asks for DSCP CS4 on the private WebSocket and [Expedited Forwarding for WebRTC audio](https://www.rfc-editor.org/rfc/rfc8837.html#section-5). Playback can continue if a priority request fails. Untick it while idle to use normal priority. The network decides how to handle these markings. This option leaves system Wi-Fi power saving, firewall rules and saved network profiles alone. To compare, stop the browser player, toggle the option and start again with the same buffer and similar network load.
