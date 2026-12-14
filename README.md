<p align="center">
  <img src="assets/anyspeaker.png" width="112" height="112" alt="">
</p>

# AnySpeaker

Play your computer’s audio through your phone’s speakers over local Wi-Fi. Scan a QR code, tap **Play** and listen in the browser. The phone needs no app or account.

[Quick start](#quick-start) · [Build and package](PACKAGING.md) · [Playback guide](GUIDE.md) · [Support AnySpeaker](#support-anyspeaker)

## Quick start

1. Connect your computer and phone to the same trusted network.
2. Open **AnySpeaker** on the computer. If you’re starting from source, follow the [build instructions](PACKAGING.md#build-from-source).
3. Scan the QR code with your phone’s camera, open the link and tap **Play**.
4. Tap **Stop** on either device when you’re done. Close the desktop app to expire the link.

Each launch creates a private link for one active listener. Keep the link and QR code private. The pairing page and Adaptive audio use unencrypted HTTP and WebSocket, so only use them on a network you trust.

## Desktop builds

| Platform | Start the app | What happens to the computer speakers |
| --- | --- | --- |
| Linux x64 | Extract the archive and run `./anyspeaker`. Run `bash install.sh` for optional GTK, GNOME and KDE integration. | Audio moves to the phone and returns when you stop. |
| Windows x64 | Extract the ZIP and open `AnySpeaker.exe`. | The computer continues playing audio. |
| macOS 14.6+ | Open `AnySpeaker.app` on Apple silicon or Intel. Allow local network and system audio access when prompted. | The computer continues playing audio. |

These are development builds. Windows and macOS still need testing on native hardware. The [packaging guide](PACKAGING.md) covers prerequisites and the manual GitHub Actions workflow.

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
