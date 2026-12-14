## What’s new in AnySpeaker 1.14.2

**Switch presets while listening.** Tap **Auto**, **Video**, **Music** or **Smooth** and playback resumes after a short pause. You can also change Speaker EQ or advanced playback settings without tapping Play again.

- The player shows which computer is sending audio.
- Playback stats are hidden by default. Turn on **Settings → Show playback stats** on your phone to see them under the computer name. Showing stats leaves diagnostic sharing off unless you enable it separately.
- Click the version at the bottom of the desktop **Settings** menu to open AnySpeaker on GitHub.

After updating, open AnySpeaker on your computer and scan the new QR code to load the updated player.

## Choose your computer

AnySpeaker runs on **Windows, Mac and Linux**. Pairing and playback work entirely over your local Wi-Fi or Ethernet network. Your audio, private link, playback controls and optional diagnostics stay between your devices.

- **Windows x64** — Open **AnySpeaker-windows-x64-setup.exe**, choose **Install**, then **Finish** to start. Find it again in Start.
- **Mac** — Open **AnySpeaker-macos-universal.dmg**, drag **AnySpeaker** to **Applications**, then open it there. Requires macOS 14.6 or later on Apple silicon or Intel.
- **Linux x64** — Extract **AnySpeaker-linux-x64.tar.gz**. Run **install.sh** in the extracted folder to install and open the app. In a terminal, use `bash install.sh`. For portable use, run `./anyspeaker`.
- **Linux AppImage** — Run `chmod +x AnySpeaker-linux-x64.AppImage` and open the file. Requires `pactl` and `parec`. Like the archive, it switches audio to the phone.
- **Linux Flatpak** — Run `flatpak install --user ./AnySpeaker-linux-x64.flatpak` and open AnySpeaker from the applications menu. Audio switches to your phone until you stop or disconnect.

You can listen on any device with speakers, a web browser and a way to scan QR codes. Connect both devices to the same trusted network, scan the QR code and select **Play** in the browser. Keep the link private. On Mac, allow local network and system audio access when prompted.

These are early builds. Windows has no publisher signature and the Mac app is locally signed without Apple notarization. Your system may warn or block the app. Native audio playback on Windows and Mac still needs testing.

## Remove AnySpeaker

In the Linux GTK app, choose **Settings → Uninstall AnySpeaker**. For either installed Linux build, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. On Windows, quit the app and choose **Settings → Apps → AnySpeaker → Uninstall**. On Mac, quit the app and move it to the Trash. For a portable copy, delete the extracted folder.

Delete the AppImage to remove it. For Flatpak, use `flatpak uninstall --user io.github.hend013.AnySpeaker`. Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
