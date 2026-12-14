## What’s new in AnySpeaker 1.14.0

- Choose **AppImage** to switch audio to your phone without installing AnySpeaker, or **Flatpak** to hear the same audio on your computer and phone. Both downloads are for Linux x64.
- The Linux desktop installer now adds one launcher. Upgrading removes the old **Uninstall AnySpeaker** shortcut. To uninstall from the GTK app, open **Settings → Uninstall AnySpeaker**.
- The setup guide covers Windows, Mac and Linux and explains what stays on your local network during playback.

## Choose your computer

AnySpeaker runs on **Windows, Mac and Linux**. Pairing and playback work entirely over your local Wi-Fi or Ethernet network. Your audio, private link, playback controls and optional diagnostics stay between your devices.

- **Windows x64** — Open **AnySpeaker-windows-x64-setup.exe**, choose **Install**, then **Finish** to start. Find it again in Start.
- **Mac** — Open **AnySpeaker-macos-universal.dmg**, drag **AnySpeaker** to **Applications**, then open it there. Requires macOS 14.6 or later on Apple silicon or Intel.
- **Linux x64** — Extract **AnySpeaker-linux-x64.tar.gz**. Run **install.sh** in the extracted folder to install and open the app. In a terminal, use `bash install.sh`. For portable use, run `./anyspeaker`.
- **Linux AppImage** — Run `chmod +x AnySpeaker-linux-x64.AppImage` and open the file. Requires `pactl` and `parec`. Like the archive, it switches audio to the phone.
- **Linux Flatpak** — Run `flatpak install --user ./AnySpeaker-linux-x64.flatpak` and open AnySpeaker from the applications menu. This version plays audio on both devices.

You can listen on any device with speakers, a web browser and a way to scan QR codes. Connect both devices to the same trusted network, scan the QR code and select **Play** in the browser. Keep the link private. On Mac, allow local network and system audio access when prompted.

These are early builds. Windows has no publisher signature and the Mac app is locally signed without Apple notarization. Your system may warn or block the app. Native audio playback on Windows and Mac still needs testing.

## Remove AnySpeaker

In the Linux GTK app, choose **Settings → Uninstall AnySpeaker**. For either installed Linux build, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. On Windows, quit the app and choose **Settings → Apps → AnySpeaker → Uninstall**. On Mac, quit the app and move it to the Trash. For a portable copy, delete the extracted folder.

Delete the AppImage to remove it. For Flatpak, use `flatpak uninstall --user io.github.hend013.AnySpeaker`. Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
