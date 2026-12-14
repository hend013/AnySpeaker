# AnySpeaker playback guide

## Quick start

Run AnySpeaker on your **Linux computer**. Listen on a phone, tablet or another device with speakers and a web browser.

1. Connect both devices to the same trusted local network over Wi-Fi or Ethernet. Open AnySpeaker on the computer playing the audio.
2. On the other device, scan the private QR code, open the link in a web browser and select **Play**. Only one device can listen at a time.
3. Select **Stop** on either device to end playback. Close the desktop app to expire the link.

**Playback works without internet access.** Your computer sends audio directly to the browser. Pairing, audio, controls and optional diagnostics stay on your local network. The optional GitHub update check is separate from playback.

If pairing fails, see [Connecting a device](FIREWALL.md). For dropouts, start with [If it stutters](#if-it-stutters). For video, try the [sync check](sync.html) on your computer.

### Bring the window back

Click the AnySpeaker waveform icon to restore the window and bring it to the front. It stays available while the app is open, even before pairing and after you stop playback. Clicking it leaves the current stream and private link alone.

- **GNOME** — Run the Linux installer to add the top bar button. Sign out and back in after installing or updating the extension. If the icon is still missing, enable **AnySpeaker** in Extensions.
- **KDE Plasma** — Open the system tray. If the icon is hidden, expand the tray and set **AnySpeaker** to always show.

## Desktop controls

Open the gear on your computer to check the capture method, get **Connection help**, open saved diagnostics, check for updates or uninstall. Click the version to open the project on GitHub. The QR code and private link are hidden during playback. Select **Stop** to pair again.

**Connection help** shows the listening address and whether this launch has received a request for the private player page. It does not identify the device or test your firewall. If the page loads but audio stalls, try **Video** on the phone to use TCP alone. See [Connecting a device](FIREWALL.md).

**Request Wi-Fi priority** starts on. Stop playback to change it. Capture and priority choices reset when you quit. See [Desktop network readings](#desktop-network-readings).

### Updates and removal

Choose **Settings → Check for updates** to contact GitHub. Checks are manual and include no audio, pairing links or diagnostics. For a private repository, choose **Use GitHub CLI** if offered. This requires a previous `gh auth login` with an account that can access the project. Flatpak uses the browser for private releases.

You can keep listening while the app checks and downloads. In-app downloads are checked against the file size and SHA-256 checksum from GitHub. Choose **Settings → Uninstall AnySpeaker** for removal options. Saved diagnostics and firewall rules stay in place.

| Installation | Finish updating | Uninstall |
| --- | --- | --- |
| Linux archive installed with `install.sh` | Choose **Install and restart**. Both installed builds use the same installer. | Confirm **Uninstall** to remove the tracked files for your account. |
| Portable archive or AppImage | Choose **Save to Downloads and quit**, then replace the extracted copy or AppImage. Make the new AppImage executable. | Open the folder, quit and delete the portable copy. |
| Flatpak | Download the bundle in the browser, then [reinstall](#flatpak) using your software manager or terminal. | Remove it in the software manager or copy the command from the dialog. |

After updating, scan the new QR code. If the check fails, you can still use the [release page](https://github.com/hend013/AnySpeaker/releases).

## Linux

Choose one x86-64 download from the [release assets](https://github.com/hend013/AnySpeaker/releases). AppImage and Flatpak use the portable Rust app. The archive includes the GTK app, GNOME extension and optional firewall helper. Close any other copy before starting.

### AppImage

In the download folder, make the file executable and start it.

```bash
chmod +x AnySpeaker-linux-x64.AppImage
./AnySpeaker-linux-x64.AppImage
```

If FUSE is unavailable, use `./AnySpeaker-linux-x64.AppImage --appimage-extract-and-run`. You need `pactl` and `parec` on the computer. Debian and Ubuntu provide both in `pulseaudio-utils`. Sound switches to the phone while you listen. To update, quit the app, replace the file and make it executable again. To uninstall, delete it.

### Flatpak

With Flatpak installed, open the downloaded bundle in your software centre or use these commands.

```bash
flatpak install --user ./AnySpeaker-linux-x64.flatpak
flatpak run io.github.hend013.AnySpeaker
```

The first install may ask to download the Freedesktop runtime from Flathub. AnySpeaker itself comes from the downloaded bundle. Open it from the applications menu after installation.

When you tap **Play**, Flatpak switches audio from your computer’s default output to your phone. Stopping or disconnecting restores the previous output. If your system blocks audio routing, AnySpeaker reports the error and stops. You can use the Linux archive or AppImage on systems that restrict Flatpak audio controls.

To update, close AnySpeaker and install the new bundle with `flatpak install --user --reinstall ./AnySpeaker-linux-x64.flatpak`. To remove it, run `flatpak uninstall --user io.github.hend013.AnySpeaker`.

### Linux archive

Download the [Linux x64 archive](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz), extract it and run **install.sh** in the extracted folder. If your file manager opens it as text, open a terminal in that folder and run `bash install.sh`. Use your desktop account without sudo. The app opens automatically after installation. Scan the QR code and select **Play**.

The installer chooses the integrated GTK app when its dependencies are available. Otherwise it installs the portable app with the same launcher. Both use the browser player described below. For a one-off session, run `./anyspeaker` directly without installing.

### Desktop installation and removal

Find **AnySpeaker** in the applications menu. Both installed builds support the [desktop icon](#bring-the-window-back) and [in-app updates and removal](#updates-and-removal).

For either installed build, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall` or use `bash uninstall.sh` in the extracted folder. For installations older than 1.12, run the new installer once to add the uninstaller. It removes the installed app, launcher, icons and GNOME extension while preserving modified files and saved diagnostics. [Firewall exceptions](FIREWALL.md) remain under your control.

When upgrading, the installer replaces recognised older launchers and carries over the GNOME button setting. It leaves customised legacy files in place. If the new diagnostics folder does not exist, the installer moves the previous folder to `$XDG_STATE_HOME/anyspeaker/`. If both folders exist, it keeps them separate.

### Stopping a stream from the desktop

Click **Stop** in the desktop window to end playback. All Linux versions restore your previous output. The window stays open and the private link still works. Select **Play** in the browser to resume without scanning the QR code again.

Use **−** to minimise the desktop window while audio keeps playing. The desktop pauses its animation until the window is restored. The browser can still display the spectrum. Use **×** in the title bar to stop any active stream and exit the app.

## Choosing playback settings

Choose a preset before you tap **Play** or switch while listening. When you switch during playback, the player reconnects automatically after a short pause. Audio may briefly return to your computer. Tap **Cancel** to stop the switch. Presets leave your speaker EQ and diagnostics choices alone.

| Preset | When to choose it | Settings |
| --- | --- | --- |
| **Auto** | Start here for everyday listening with low delay. | WebRTC · Opus at 256 kbps. If WebRTC is unavailable, the player uses the Video settings. |
| **Video** | Voices sound out of sync with the picture. Late audio may skip to catch up. | Adaptive · Opus at 192 kbps · Video sync (48 ms) |
| **Music** | You want lossless stereo and have a strong Wi-Fi signal. | Adaptive · 16-bit FLAC · Balanced (125 ms) |
| **Smooth** | Audio cuts out and you can accept a little more delay. | Adaptive · Opus at 192 kbps · Smooth (190 ms) |

During playback, the player shows the name of the computer sending audio. Turn on **Settings → Show playback stats** to see bitrate, network round trip time and, for Adaptive, queued audio and gaps below the computer name. This setting starts off. The browser remembers your choice for this address when local storage is available. Showing stats does not enable diagnostic sharing.

Capture starts with PulseAudio or PipeWire’s PulseAudio compatibility layer. The GTK build uses GStreamer. The portable archive and AppImage use `parec` by default and need `pw-record` for direct capture. Flatpak uses the PulseAudio socket only. Where available, to try direct capture, stop playback, open the **Settings** gear at the top right and tick **Direct PipeWire capture** under **Advanced capture**. Untick it to switch back. Changes apply the next time you select **Play**.

To listen with the screen locked, tap **Play** and wait for audio to start before locking the phone. Both WebRTC and Adaptive request a media playback session where the browser supports it. If the audio stutters or stops, try keeping the player page visible. Mobile operating systems can slow down browser timers or suspend audio in the background.

During Adaptive playback the player shows a warning if two consecutive 100 ms timer callbacks run at least 200 ms late. The warning clears after five seconds without further sustained delays.

The page and WebSocket use the existing TCP port 8090. WebRTC uses UDP 8090 on the same private IPv4 address. No firewall or router changes are made. Only use this on trusted networks. The page and adaptive stream use unencrypted HTTP and WebSocket. Keep the private link to yourself.

### Watching singers or spoken video

Start with **Auto** and the default desktop capture setting. To compare Auto with Adaptive Opus, tap **Video** while listening. Both use 10 ms stereo packets. Video sync starts with a small queue and holds a little more audio when delivery becomes uneven. It drops stale audio after a long stall so the sound can catch up to the picture. If you hear gaps and uninterrupted music matters more, try **Balanced** or **Smooth**.

For a quick check, open [the sync test](sync.html) on the PC while streaming. Click **Start sync check**. If the tick follows the dot crossing the line, advance the tick until they match. This estimates the offset by ear. It only changes the test. For a video player that supports audio offsets, try advancing the audio by that amount and fine-tune it against the actual video. AnySpeaker captures desktop sound and has no access to the video's timestamps.

### Audio quality

On the phone, open **Settings → Advanced playback**. Under **Connection**, choose **WebRTC · Opus** to adjust **Audio quality**, or **Adaptive** to set **Audio format** and **Buffer**. If your choices differ from all four presets, the player shows **Custom playback** when idle. Changing these settings while listening automatically restarts playback. All modes use stereo at 48 kHz. The data rates below exclude network overhead.

| Connection | Audio | Data rate | When to use it |
| --- | --- | ---: | --- |
| Adaptive | Opus · 192 kbps | 192 kbps | Default for Adaptive. Uses the same private WebSocket as other Adaptive codecs. |
| Adaptive | Compressed stereo | 389 kbps with Video sync, otherwise 387 kbps | IMA ADPCM. Also used automatically if the browser cannot load the Opus decoder. |
| Adaptive | Original · 16-bit PCM | 1.536 Mbps | Uncompressed 16-bit audio. |
| Adaptive | Lossless · 16-bit FLAC | Variable | Preserves the 16-bit samples sent by the PC. Usually uses less bandwidth than 16-bit PCM. Noisy audio can take slightly more. |
| Adaptive | 24-bit PCM | 2.304 Mbps | Uncompressed audio for sources with more than 16 bits of precision. Needs the most bandwidth. |
| WebRTC · Opus | Opus · 128, 256 or 320 kbps | Selected target | Defaults to 256 kbps for music. Lower it to reduce traffic or try 320 kbps on a stable network. |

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

The target describes queued audio. Total speaker delay also includes capture, transmission and device latency. Video sync uses output blocks of up to 512 frames and a 64 KiB stereo input buffer. Depth varies by the packet and rendering cadence. If adding a packet would push the queue past 125 ms, the player clears the backlog. The other presets use 1,024-frame output blocks and a 1 MiB input buffer. Their targets relax after 25 seconds without a new high. A pause where capture produces no samples can still cause a gap. The player discounts missing capture time when choosing the next target. If those samples arrive in a burst, the player adapts to the burst. When data is too old the player returns to recent audio. Stop and select Play to start with a fresh target.

### WebRTC playback and recovery

The PC encodes low-delay stereo Opus at 48 kHz with 480 sample frames per packet. It passes the format information through immediately and starts sending fresh audio once WebRTC connects. This avoids a burst of old audio at startup. The selected bitrate is a target and can vary with the music. WebRTC and Video sync both request shorter capture intervals from the default capture source. No system audio settings are changed permanently.

Where the browser supports [jitterBufferTarget](https://developer.mozilla.org/en-US/docs/Web/API/RTCRtpReceiver/jitterBufferTarget), the player requests one 10 ms frame of buffering to start. It checks for packet loss, discarded packets, at least 480 concealed samples after excluding reported silent concealment, or jitter above the current request. If the browser is already targeting at least another frame of buffering, the app leaves that extra margin to the browser. Otherwise, it increases the request by 10 ms up to 40 ms when needed. After two readings without a need for extra buffering, the app steps down by 10 ms. The browser chooses the actual delay. Other receivers keep their own buffering policy. The Adaptive buffer selector appears only in Adaptive mode.

The browser and PC exchange local connection candidates directly. The app uses no external signalling or relay service. A firewall or browser restriction can prevent the media connection. If setup fails or takes longer than eight seconds, the foreground player automatically switches to Adaptive. After a connection succeeds, a disconnection gets four seconds to resolve. A sustained disconnection, a failed connection or six seconds without incoming packets can trigger recovery. The player tries up to two reconnects before switching to Adaptive. It keeps the selected Adaptive audio and buffer settings, EQ and diagnostic sharing choice. Audio may briefly return to the PC while the new stream connects. **Stop** and **Cancel** end recovery.

A long network stall can leave the sound behind the picture even after delivery recovers. The browser may also raise its own target during a stall. When network timing settles, the player can catch up after one reading of at least 500 ms of actual buffering, or two consecutive readings of at least 250 ms. It uses the measured delay even if the browser has raised its target to match.

When the desktop visualiser goes from active to silent, the player checks for a backlog immediately. A flat visualiser can also mean a quiet passage in the music. The player leaves healthy audio alone and only clears the queue if the receiver reports at least 250 ms buffered. The extra check runs locally at most once every 750 ms and leaves the diagnostic reporting interval unchanged.

Recovery reconnects the media on the same private socket, skipping old audio. This can cause a brief pause. The desktop keeps the same output and listener during recovery. Automatic resync requires active playback, a visible page and receiver statistics. It is limited to once per minute per connection. The regular recovery and fallback rules still apply if setup fails.

If the browser pauses audio, use the playback control or **Resume audio**. Tap **Auto** to try WebRTC again.

## Desktop network readings

During Adaptive playback, **TCP** shows the estimated round trip to the listener. **Queue** includes unsent bytes and bytes awaiting acknowledgement. **Unsent** shows just the bytes that have yet to leave the computer. Hover over the readings for unacknowledged segments and retransmissions. These readings stay local, work without diagnostic sharing and are hidden when the system cannot supply them or when WebRTC carries the audio.

The PC samples its active audio socket approximately every 50 ms. A brief queue increase can be normal. Compare sustained increases with arrival delays and playback gaps in the browser. A network acknowledgement can arrive before the browser has processed the audio, so this queue and the player’s buffer measure different things.

## Optional diagnostic reports

In the browser, open **Settings → Playback diagnostics** and turn on **Send diagnostics to this PC**. It starts off on every new page. You can change it before or during playback without interrupting audio. Your choice lasts for this page, including Stop, Play and automatic reconnects. Turning it off immediately stops new reports. The on-screen measurements still work.

The player sends a small report about every two seconds during playback over the existing private WebSocket. It confirms when the PC saves a report. If you opt in partway through playback, reporting starts with fresh counters. No audio samples, names, device identifiers, addresses or pairing links are saved in the reports. There is no external reporting service. As with the player itself, use trusted Wi-Fi because the connection is unencrypted.

- **Adaptive** reports include the selected buffer, current target, queue depth, peak unacknowledged audio, sample rate, clock adjustment, capture and arrival intervals, dispatch and timer delays, late timer count, whether the page was hidden during the interval, interruptions, resets, skipped and discarded audio, empty time and underruns. The most recent new underrun in each interval includes the timing measurements for that event. Video sync also includes the latest capture age in `capture_age_ms` when available.
- **WebRTC** reports include received and lost packets, recent loss in parts per million, received audio bitrate, concealed samples and concealment events. Where available, they also include jitter, measured buffer delay, the browser’s target and estimated minimum, the app’s buffer request, discarded packets, silent concealed samples, page visibility, timer delay, media transport (UDP or TCP) and the selected ICE path’s round trip time. The first measurement establishes a baseline. Receivers without statistics may be unable to send these reports.
- Both include the interval and most recent WebSocket round trip time when available. The PC records the receipt time, elapsed sharing time, app version, codec, speaker EQ setting and capture mode. Missing measurements appear as `null`. Counts are changes over the reporting interval.

During WebRTC sharing, the desktop app adds an `rtp` section. It records whether the PC requested high priority, the number of media reconnects to clear stale audio, the length of the PC measurement interval, the number of packets entering WebRTC and the longest interval between them in microseconds. It also counts intervals below 5 ms and above 15 ms. The expected interval is 10 ms. The first PC interval can be longer than the browser interval while the receiver establishes its baseline. Network and scheduling delays can shift events into adjacent reports. Compare trends across several reports.

When sharing is enabled, Adaptive reports also include a PC-generated `tcp` section when socket statistics are available. It includes priority, sample count, peak round trip, peak queued and unsent bytes, peak unacknowledged segments, retransmissions, skipped visualiser updates and immediate receipt requests. Each interval starts fresh. The PC does not record addresses or packet contents. Turning off sharing clears the reporting counters and leaves the local display running.

After the first report, choose **Settings → Open diagnostics folder** in the desktop window. Each line in `diagnostics.jsonl` is a separate JSON record. At 4 MiB the log rolls over to `diagnostics.previous.jsonl`, replacing the older copy. Switching off leaves previously sent reports on the PC. To clear them, switch off sharing and delete both files from the appropriate folder.

| Installation | Diagnostics folder |
| --- | --- |
| Linux archive and AppImage | `$XDG_STATE_HOME/anyspeaker/`, normally `~/.local/state/anyspeaker/` |
| Flatpak | `~/.var/app/io.github.hend013.AnySpeaker/.local/state/anyspeaker/` |

## If it stutters

Open **Settings → Playback diagnostics** in the browser. These measurements cover the current connection. **Recent underruns** shows the last five events, newest first. Each entry pairs the arrival interval with the PC capture interval, dispatch delay, browser timer delay, audio clock state and queue depth after the previous packet. Times are relative to the audio clock. Compare values in the same entry to investigate a specific gap.

- **Estimated PC to Web Audio** is shown for Video sync once packet timing and a network round trip are available. It adds the first sample’s age at capture pull, desktop dispatch time, half the latest RTT and the queue ahead of that sample. Network asymmetry, the browser, speaker output and the video player can all affect actual lip sync.
- **Unacknowledged audio** estimates how much audio the PC has sent without a receipt from the player. It includes the acknowledgement interval and return trip, so it can exceed the network delay. **Skipped by PC** counts audio the desktop chose to skip to catch up.

- **PC capture** measures the longest interval between audio packets from the desktop capture worker. A long interval here can reflect capture, scheduling or backpressure. If both capture methods are available, stop playback and change **Direct PipeWire capture** under **Advanced capture**. Keep the player settings the same for both tests.
- **PC dispatch** measures how long packets waited for the desktop main loop before being passed to the WebSocket.
- **Browser** measures the longest interval between browser audio message callbacks. Large intervals here with short PC intervals point to network delivery or browser scheduling. Browser timer delays and interruptions give additional context. These are independent maxima and may occur at different times.
- **Scheduled** shows how much audio the browser had scheduled after the previous packet. The prior queue can be slightly larger because it includes samples waiting for the next output block. **Timer ticks** counts how many callbacks ran between audio packets. A positive count means the page was still running during part of the wait. Zero ticks alone cannot identify the cause. The event also records whether the page was hidden and whether timers were running late when the gap was detected.
- **Underruns** count times the player exhausted scheduled audio. Empty time estimates the total duration before playback resumed. Stale audio removed counts old content abandoned on interruptions and excessive backlogs. None of these values measures Wi-Fi packet loss. RTT is the round trip time for the control message.
- **WebRTC diagnostics** show the receiver’s recent loss percentage and buffer delay. Late arrivals can reduce the cumulative lost packet count. The displayed percentage has a floor of zero. Buffer delay and browser target use changes in the [WebRTC delay counters](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferdelay) divided by the samples emitted during that interval. The [minimum buffer estimate](https://www.w3.org/TR/webrtc-stats/#dom-rtcinboundrtpstreamstats-jitterbufferminimumdelay) reflects how much buffering the browser considers necessary given the network conditions. Compare it with the measured delay and the app’s request. A long PC packet interval points to capture, encoding or scheduling on the desktop. Regular PC intervals alongside discarded packets or concealment in the browser point to delays further along the path. The media path and control socket can have different round trip times. Speaker output adds further delay.
- A flat spectrum can mean the application is pinned to another output. Choose **AnySpeaker** as the app’s output in the PC audio mixer. The speaker test plays a tone on the receiving device.

**Request Wi-Fi priority** asks for DSCP CS4 on the private WebSocket and [Expedited Forwarding for WebRTC audio](https://www.rfc-editor.org/rfc/rfc8837.html#section-5). Playback can continue if a priority request fails. Untick it while idle to use normal priority. The network decides how to handle these markings. AnySpeaker leaves system Wi-Fi power saving, firewall rules and saved network profiles alone. To compare, stop the browser player, toggle the option and start again with the same buffer and similar network load.
