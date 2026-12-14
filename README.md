<p align="center">
  <img src="assets/anyspeaker.png" width="72" height="72" alt="">
</p>

<h1 align="center">AnySpeaker</h1>

<p align="center">
  <strong>My monitor doesn’t have speakers. My&nbsp;phone&nbsp;does.</strong><br>
  Play audio from your Windows PC, Mac or Linux computer through your phone.<br>
  Your audio stays on your local network.<br>
  Scan the QR code and tap <strong>Play</strong>. No phone app or account needed.
</p>

<p align="center">
  <strong><a href="#download-anyspeaker">Download for Windows, Mac or Linux</a></strong> · <a href="#quick-start">See how to connect</a>
</p>

<p align="center">
  <a href="docs/screenshots/linux.png"><img src="docs/screenshots/linux.png" width="440" align="middle" alt="AnySpeaker streaming stereo audio from a computer, with a live spectrum and a Stop button"></a>
  <a href="docs/screenshots/player.png"><img src="docs/screenshots/player.png" width="240" align="middle" alt="Mobile browser player showing the same audio spectrum, four playback presets, speaker EQ and a Settings gear"></a>
  <br>
  <sub>AnySpeaker on your computer and the player in your phone’s browser.</sub>
</p>

I’ve never been smart enough to buy a monitor with speakers, nor do I want to spend the money on a comfortable headset or a set of speakers.

So instead, I made this.

Leave the video playing on your computer and sit your phone under the monitor. Even that old tablet in the drawer can do the job if it’s got speakers, a browser and a way to scan a QR code.

## Download AnySpeaker

AnySpeaker is free and open source. You only need to install it on the **computer playing the audio**.

| Download | How to get it running |
| --- | --- |
| **[Windows](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-windows-x64-setup.exe)**<br>10 or 11 · x64 | Open the installer, select **Install**, then **Finish**. You’ll find AnySpeaker in **Start**. |
| **[Mac](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-macos-universal.dmg)**<br>macOS 14.6+ | Open the disk image, drag **AnySpeaker** into **Applications** and open it from there. The same download works on Apple silicon and Intel. |
| **[Linux archive](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz)**<br>x64 | Extract it and run `bash install.sh` without sudo. Choose this for the GTK app, GNOME top bar button and firewall helper. |
| **[Linux AppImage](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.AppImage)**<br>x64 | [Make the file executable](docs/GUIDE.md#appimage) and open it. Audio switches to your phone until you stop. |
| **[Linux Flatpak](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.flatpak)**<br>x64 | [Install the downloaded `.flatpak` file](docs/GUIDE.md#flatpak) and launch AnySpeaker from the applications menu. Audio switches to your phone until you stop. |

**A heads-up for Windows and Mac users**<br>
The Windows installer is unsigned. The Mac app is locally signed and hasn’t been notarised by Apple. Your computer may warn you or block the app. Playback on both platforms still needs testing on real hardware.

[Releases and checksums](https://github.com/hend013/AnySpeaker/releases) · [Requirements](docs/PACKAGING.md#requirements) · [Build from source](docs/PACKAGING.md#build-from-source) · [Uninstall](#uninstall)

## Quick start

Connect your phone and computer to the **same trusted local network**. Both can use Wi-Fi, or your computer can connect by Ethernet. Avoid public Wi-Fi and guest networks.

1. **Open AnySpeaker** on your computer and put on a song or video. On a Mac, allow local network and system audio access when prompted.
2. **Scan the QR code** with your phone and open the link in your browser. You may see **Not Secure** beside the address because the player uses HTTP.
3. **Tap Play** and keep that page in the foreground while you listen.

Select **Stop** on either device when you’re done. On Linux, sound switches back to your computer. On Windows and Mac, you’ll hear it on both devices while streaming.

<!-- demo:start -->
<p align="center">
  <a href="docs/demo/anyspeaker.mp4"><img src="docs/demo/anyspeaker.gif" width="800" alt="Open AnySpeaker on the computer, scan its QR code with your phone, open the link and tap Play. Both devices show the music playing."></a><br>
  <strong><a href="docs/demo/anyspeaker.mp4">Watch the demo (16s, silent MP4)</a></strong><br>
  <sub>The camera view is illustrated. To connect, scan the QR code in your own AnySpeaker window.</sub>
</p>
<!-- demo:end -->

### What stays on your network?

**Nothing from your AnySpeaker listening session leaves your network.** Your computer serves the player directly to your browser. Pairing, audio, playback controls and any diagnostics you choose to share stay between your devices. You can pair and listen without internet access.

If you choose **Check for updates** in the Linux GTK app, it contacts GitHub. That request includes no audio, pairing links or diagnostics.

**Keep the QR code and link to yourself.** The player page, controls and Adaptive audio are unencrypted. Anyone on your network with the link could hear your computer’s audio, including notifications. Only one device can listen at a time. The link stops working when you close the desktop app.

## Playback

Start with **Auto**. Tap another preset while listening and playback resumes automatically after a short pause.

| What’s happening | What I’d try |
| --- | --- |
| Voices are out of sync | Choose **Video** to keep the sound close to the picture. |
| I want lossless sound | Choose **Music** on a strong Wi-Fi connection. |
| Audio keeps cutting out | Try **Smooth**. It adds a little delay to help with dropouts. |
| Dialogue is hard to hear | Turn on **Speaker EQ · Clear vocals**. |

Tap the gear at the top right to turn on **Show playback stats** or open **Advanced playback**. The [playback guide](docs/GUIDE.md#choosing-playback-settings) explains how the presets choose a connection, audio format and buffer.

## Need a hand?

<details>
<summary><strong>Why is Safari or Chrome warning me about the connection?</strong></summary>

**“Not Secure” beside the address** is expected when you open AnySpeaker’s HTTP link. Your computer sends the player page directly to your phone. WebRTC encrypts the audio stream, but the page that sets it up still uses HTTP.

**If you see a certificate error or “This Connection Is Not Private”, don’t bypass it.** Close the tab and scan the current QR code on your own computer. AnySpeaker’s link starts with `http://` and uses port `8090`. If the warning persists, leave the page closed. AnySpeaker won’t ask you to sign in or install a certificate.

</details>

<details>
<summary><strong>I scanned the QR code but the page won’t open.</strong></summary>

Scan the code in the current window. You get a new link each time you open AnySpeaker. If you’re on guest Wi-Fi, the network may prevent the devices from talking to each other.

The [connection guide](docs/FIREWALL.md) covers firewall settings. The pairing page and Adaptive audio use HTTP and WebSocket over TCP 8090. WebRTC also uses UDP 8090.

If you used the Linux archive installer, run `~/.local/bin/anyspeaker-firewall 192.168.1.42` with your phone’s IP address to preview [nftables, iptables, UFW or firewalld rules](docs/FIREWALL.md#linux). The preview makes no changes.

</details>

<details>
<summary><strong>The page opens but I can’t hear anything.</strong></summary>

Tap **Test speaker**. If you can’t hear the tone, check your phone’s volume and audio output. If you can, check that something’s playing on your computer. On Linux, look for **AnySpeaker** in the sound mixer and check that your app is playing through it.

If there’s still no sound, choose **Adaptive** under **Settings → Advanced playback → Connection**. If playback has stopped, tap **Play**.

</details>

<details>
<summary><strong>The audio keeps dropping out.</strong></summary>

Keep the player in the foreground and open **Settings → Playback diagnostics**. The [troubleshooting guide](docs/GUIDE.md#if-it-stutters) explains what to look for. Diagnostics stay on your phone unless you choose to send them to your computer. Once a report arrives, open **Settings → Open diagnostics folder** on the computer.

</details>

## Uninstall

Just updating? In the Linux GTK app, open the **Settings** gear and select **Check for updates**. You can also quit AnySpeaker and install the new download over the existing copy.

To remove AnySpeaker, undo any [firewall rules](docs/FIREWALL.md) you added. Quit the app first if you’re removing it from outside AnySpeaker.

- **Windows** — Go to **Settings → Apps**, find **AnySpeaker** and choose **Uninstall**.
- **Mac** — Move **AnySpeaker** from **Applications** to the Trash and eject the disk image.
- **Linux archive** — Choose **Settings → Uninstall AnySpeaker** in the GTK app. For either installed build, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. For a portable copy you ran without installing, delete the extracted folder.
- **AppImage** — Delete the file.
- **Flatpak** — Run `flatpak uninstall --user io.github.hend013.AnySpeaker`.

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
