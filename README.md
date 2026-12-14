<p align="center">
  <img src="assets/anyspeaker.png" width="112" height="112" alt="">
</p>

# AnySpeaker

Play your computer’s audio through your phone’s speakers over local Wi-Fi. Scan a QR code, tap **Play** and listen in the browser. The phone needs no app or account.

## Download AnySpeaker

Choose your **computer** below. Your phone only needs a browser.

| Download | Install and start |
| --- | --- |
| **[Windows x64 · Setup](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-windows-x64-setup.exe)** | Open the installer. Choose **Install**, then **Finish** to open AnySpeaker. Find it again in **Start**. |
| **[Mac · Apple silicon and Intel](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-macos-universal.dmg)** | Open the disk image, drag **AnySpeaker** into **Applications** and open it there. Requires macOS 14.6 or later. |
| **[Linux x64 · Archive](https://github.com/hend013/AnySpeaker/releases/latest/download/AnySpeaker-linux-x64.tar.gz)** | Extract the folder and run **install.sh** to install and open AnySpeaker. In a terminal, use `bash install.sh` without sudo. Find it again in **Applications**. |

[All releases and checksums](https://github.com/hend013/AnySpeaker/releases) · [Uninstall](#uninstall) · [Build from source](PACKAGING.md#build-from-source) · [Support AnySpeaker](#support-anyspeaker)

Windows builds are unsigned. The Mac app is locally signed and hasn't been notarized by Apple. Your system may warn or block installation. Audio playback on Windows and Mac still needs testing on real devices.

## Quick start

1. Connect your phone and computer to the same trusted network.
2. Open **AnySpeaker** on your computer. Scan the QR code with your phone’s camera and open the link.
3. Tap **Play**. On Mac, grant local network and system audio permissions when prompted.
4. Tap **Stop** on either device when you’re done. Linux restores your previous audio output. Windows and Mac keep playing through the computer speakers throughout.

Each launch creates a private link for one listener. Close the app to expire the link. Keep the QR code and link private. The pairing page and Adaptive audio use unencrypted HTTP and WebSocket.

## Uninstall

Quit AnySpeaker first. If you added firewall rules, use the [firewall guide](FIREWALL.md) to undo them before removing the app.

- **Windows** — Open **Settings → Apps**, find **AnySpeaker** and choose **Uninstall**.
- **Mac** — Move **AnySpeaker** from **Applications** to the Trash. Eject the disk image.
- **Linux** — Open **Uninstall AnySpeaker** in the applications menu and confirm. You can also run `~/.local/bin/anyspeaker-uninstall`. For portable use, run `./anyspeaker` directly after extraction and delete that folder to remove it.

Saved [diagnostics](PACKAGING.md#connecting-and-stopping) stay on your computer. To update, quit AnySpeaker and install the new download over the existing copy.

## Playback

Start with **WebRTC** for low-delay stereo. If the phone page opens but playback stalls, try **Adaptive**. It can carry audio over the same TCP connection as the player.

- For video, try **Adaptive → Video sync** to keep voices aligned with the picture.
- For music, choose Opus, FLAC or uncompressed PCM. The [playback guide](GUIDE.md#choosing-playback-settings) explains the bandwidth and latency tradeoffs.
- If the phone cannot open the page, see [firewall setup](FIREWALL.md). Pairing and Adaptive use TCP 8090. WebRTC also uses UDP 8090.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the project layout, local checks and what to include in a bug report. Leave QR codes, private links and raw diagnostics out of issues and screenshots.

## Support AnySpeaker

If AnySpeaker is useful to you, you can support development on [Ko-fi](https://ko-fi.com/hendo13) or [Buy Me a Coffee](https://buymeacoffee.com/hendo13).

## License

AnySpeaker is available under the [MIT license](LICENSE). The embedded Opus decoder has its [own license](assets/opus-LICENSE.txt).
