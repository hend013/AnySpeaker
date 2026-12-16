<p align="center">
  <img src="assets/anyspeaker.png" width="72" height="72" alt="">
</p>

<h1 align="center">AnySpeaker</h1>

<p align="center">
  <strong>My monitor doesn’t have speakers. My&nbsp;phone&nbsp;does.</strong><br>
  Play audio from your Linux computer through your phone.<br>
  Your audio stays on your local network.<br>
  Scan the QR code and tap <strong>Start Stream</strong>. No phone app or account needed.
</p>

<p align="center">
  <strong><a href="#download-anyspeaker">Download for Linux</a></strong> · <a href="#quick-start">See how to connect</a>
</p>

<p align="center">
  <a href="docs/screenshots/linux.png"><img src="docs/screenshots/linux.png" width="410" align="middle" alt="AnySpeaker on Linux streaming to a phone and tablet, with a live spectrum, Stop all and Add device"></a>
  <a href="docs/screenshots/player.png"><img src="docs/screenshots/player.png" width="252" align="middle" alt="Phone player showing album artwork, a live spectrum, playback presets, speaker EQ and media controls with a seek bar"></a>
  <br>
  <sub>AnySpeaker streaming to two devices, with playback controls in the phone’s browser.</sub>
</p>

I’ve never been smart enough to buy a monitor with speakers, nor do I want to spend the money on a comfortable headset or a set of speakers.

So instead, I made this.

Leave the video playing on your computer and sit your phone under the monitor. Even that old tablet in the drawer can do the job if it’s got speakers, a browser and a way to scan a QR code.

## Download AnySpeaker

AnySpeaker is free and open source. All three **Linux x86-64** downloads run the same GTK app with the same controls and audio engine. The app follows your [light or dark style and accent colour](docs/GUIDE.md#appearance). Each includes GTK, GStreamer, the audio codecs and the tools to switch your sound output. Your computer needs PulseAudio or PipeWire with PulseAudio support. Your phone or tablet just needs a browser.

| Download | How to get it running |
| --- | --- |
| **[Linux ZIP](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.zip)** | [Extract the whole folder](docs/GUIDE.md#linux-archive) and run `./anyspeaker`. For desktop shortcuts and the optional per-device firewall helper, run `bash install.sh` without sudo. |
| **[Linux AppImage](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.AppImage)** | [Make the file executable](docs/GUIDE.md#appimage) and open it. |
| **[Linux Flatpak](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.flatpak)** | [Install the downloaded `.flatpak` file](docs/GUIDE.md#flatpak) and launch AnySpeaker from the applications menu. |

Open **Settings → [Desktop shortcuts](docs/GUIDE.md#desktop-shortcuts)** for the applications menu and desktop icon. On GNOME, setup also adds a Dash pin, a Quick Settings shortcut and a top-bar button while the app is open. Sign out and back in once to load the extension.

The [Linux tar.gz](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz) has the same contents as the Linux ZIP and keeps existing update links working. GitHub’s **Source code (zip)** is for building the app yourself.

[Releases and checksums](https://github.com/hend013/AnySpeaker/releases) · [Requirements](docs/PACKAGING.md#requirements) · [Build from source](docs/PACKAGING.md#build-from-source) · [Uninstall](#uninstall)

## Quick start

Connect your phone and computer to the **same trusted local network**. Both can use Wi-Fi, or your computer can connect by Ethernet. Avoid public Wi-Fi and guest networks.

1. **Open AnySpeaker** on your computer and put on a song or video.
2. **Scan the QR code** with your phone and open the link in your browser. You may see **Not Secure** beside the address because the player uses HTTP.
3. When you see **Paired successfully**, tap **Start Stream**. Wait until you hear audio before [locking your phone](docs/GUIDE.md#listen-with-the-screen-locked).

To listen together, select **Add device** on the computer and scan the same QR code on each phone or tablet. Tap **Start Stream** on each device when you’re ready. Up to eight browser pages can stay paired and stream at once. Everyone listening can [play, pause or skip tracks](docs/GUIDE.md#control-playback-from-your-phone) on the computer. Each listener can choose their own audio quality.

Edit **Device name** on the pairing screen or in **Settings** while listening. Use your phone’s physical buttons to adjust the listening volume. AnySpeaker keeps its temporary output at 100% and leaves your PC speakers’ volume and mute settings alone. [How volume works](docs/GUIDE.md#manage-device-volume)

On the computer, [**Connected devices**](docs/GUIDE.md#connected-devices) lists each paired browser page. Click **Disconnect** beside a device to remove it and end its stream. Other listeners keep playing. Tap **Reconnect and Resume** on the device to pair again. If you see **Connection closed**, open AnySpeaker on the computer and scan the QR code again.

On your device, tap **Stop Stream** and choose **Stop and stay paired** or **Stop and disconnect**. On the computer, **Stop all** ends all streams and keeps devices paired. The computer restores its previous audio output when the last listener stops or disconnects.

<!-- demo:start -->
<p align="center">
  <a href="docs/demo/anyspeaker.mp4"><img src="docs/demo/anyspeaker.gif" width="800" alt="Open AnySpeaker, scan the QR code and open the link. When the phone shows Paired successfully, tap Start Stream. Both screens show the music playing."></a>
</p>

<details>
<summary>See the phone controls in light mode</summary>

<p align="center">
  <a href="docs/demo/paired.png"><img src="docs/demo/paired.png" width="236" alt="Phone paired with Studio PC, ready to edit the device name, test the speaker or tap Start Stream"></a>
  <a href="docs/demo/playing.png"><img src="docs/demo/playing.png" width="236" alt="Music playing from Studio PC with Auto selected and controls to pause, skip or seek"></a>
  <a href="docs/demo/stop.png"><img src="docs/demo/stop.png" width="236" alt="Stop streaming dialog offering Stop and stay paired, Stop and disconnect or Cancel"></a>
</p>

</details>
<!-- demo:end -->

By default, everyone listening sees the current track, artwork and progress when available. If the media player supports seeking, anyone listening can drag the progress bar for everyone. To hide these details and disable seeking, turn off [**Share now playing information**](docs/GUIDE.md#share-now-playing-information) under **Settings → Privacy** on your computer.

### What stays on your network?

**Pairing and playback work offline.** Your computer serves the player directly to your browser. Audio, playback controls and any diagnostics you choose to share stay between your devices.

Now playing is on each time AnySpeaker starts. All streaming devices can see media details, including video titles. When a media app supplies an online cover, the PC can request it over HTTPS. The artwork provider can see the requested image and your public IP address. The PC sends a small preview to your listeners over the local network.

If you choose **Settings → Check for updates** on your computer, AnySpeaker contacts GitHub. That request includes no audio, pairing links or diagnostics.

**Keep the QR code and link to yourself.** The player page, controls and Adaptive audio are unencrypted. Anyone on your network with the link could join, hear your computer’s audio including notifications, and control media playback. The link stops working when you close the desktop app.

## Playback

Start with **Auto**. It adjusts audio quality when Wi-Fi is uneven. Tap another preset while listening and playback resumes after a short pause. AnySpeaker keeps the audio off your PC speakers during the switch.

| What’s happening | What I’d try |
| --- | --- |
| Voices are out of sync | Choose **Video** to keep the sound close to the picture. |
| I want lossless sound | Choose **Music** on a strong Wi-Fi connection. |
| Audio keeps cutting out | Try **Smooth**. It adds a little delay to help with dropouts. |
| Dialogue is hard to hear | Turn on **Speaker EQ · Clear vocals**. |
| I only want audio from one app | Choose [**Audio source**](docs/GUIDE.md#stream-one-application) under **Settings → Advanced capture** on the computer. |
| Nearby phones sound out of step | Turn on [**Sync devices**](docs/GUIDE.md#sync-devices) under **Settings → Advanced playback** on each one. |

Tap the gear and enable **Show connection quality** to see the connection rating and playback stats. **Low power mode** slows the spectrum animation. The [playback guide](docs/GUIDE.md#choosing-playback-settings) covers buffering, audio formats and automatic reconnection.

## Need a hand?

<details>
<summary><strong>Why is Safari or Chrome warning me about the connection?</strong></summary>

**“Not Secure” beside the address** is expected when you open AnySpeaker’s HTTP link. Your computer sends the player page directly to your phone. WebRTC encrypts the audio stream, but the page that sets it up still uses HTTP.

</details>

<details>
<summary><strong>I scanned the QR code but the page won’t open.</strong></summary>

Scan the code in the current window. You get a new link each time you open AnySpeaker. Check that both devices are on the same trusted network. Guest Wi-Fi may prevent them from talking to each other.

On the computer, open **Settings → Set up firewall…** to check whether the player page has been requested. Review the interface, PC address and private subnet. Pairing and Adaptive use TCP 8090. WebRTC also needs UDP 8090. If the page already opens, you can leave TCP unchecked.

If access is blocked, select only the ports you need. Choose **Allow access**, approve the desktop prompt and save the undo commands. These rules persist and apply to the whole subnet. See the [connection guide](docs/FIREWALL.md#linux) for manual Flatpak setup or access for just one device.

</details>

<details>
<summary><strong>The page opens but I can’t hear anything.</strong></summary>

Tap **Test speaker**. If you can’t hear the tone, check your phone’s volume and audio output. If you can, check that something’s playing on your computer. Look for **AnySpeaker** in the sound mixer and check that your app is playing through it.

If there’s still no sound, choose **Adaptive** under **Settings → Advanced playback → Connection**. If playback has stopped, tap **Start Stream**. After [allowing UDP 8090](docs/FIREWALL.md#linux), select **Auto** again to retry WebRTC.

</details>

<details>
<summary><strong>The audio keeps dropping out.</strong></summary>

Keep the player in the foreground and open **Settings → Playback diagnostics**. The [troubleshooting guide](docs/GUIDE.md#if-it-stutters) explains what to look for. Diagnostics stay on your phone unless you choose to send them to your computer. Once a report arrives, open **Settings → Open diagnostics folder** on the computer.

</details>

## Uninstall

Just updating? Open the desktop **Settings** gear and select **Check for updates**. Follow the [steps for your installation](docs/GUIDE.md#updates-and-removal). You can also quit AnySpeaker and install the new download over the existing copy.

Choose **Settings → Uninstall AnySpeaker** on your computer for removal options. Undo any [firewall rules](docs/FIREWALL.md) you added. Quit the app first if you’re removing it from outside AnySpeaker.

- **Linux ZIP or tar.gz** — If you used `install.sh`, run `~/.local/bin/anyspeaker-uninstall`. Otherwise, delete the extracted folder.
- **AppImage** — Remove any shortcuts in **Settings → Desktop shortcuts**, then delete the file.
- **Flatpak** — If you set up extra shortcuts, run the removal command in **Settings → Desktop shortcuts** first. Then run `flatpak uninstall --user io.github.hend013.AnySpeaker`.

Any [saved diagnostics](docs/GUIDE.md#optional-diagnostic-reports) stay on your computer.

## Contributing

If something’s broken, [open an issue](https://github.com/hend013/AnySpeaker/issues/new/choose) and let me know what you were doing, which devices you used and what happened. Please leave out QR codes, private links and raw diagnostics.

The [contributing guide](docs/CONTRIBUTING.md) covers the code and tests. The [protocol reference](docs/PROTOCOL.md) explains how the audio gets from your computer to your browser.

## Support AnySpeaker

If I’ve saved you buying a set of speakers, you can shout me a coffee.

<p>
  <a href="https://ko-fi.com/hendo13"><img src="docs/badges/ko-fi.png" height="30" alt="Support me on Ko-fi"></a>
  &nbsp;
  <a href="https://buymeacoffee.com/hendo13"><img src="docs/badges/buy-me-a-coffee.png" height="30" alt="Buy me a coffee"></a>
</p>

## License

AnySpeaker is available under the [MIT license](LICENSE). The embedded Opus decoder has its [own license](assets/opus-LICENSE.txt).
