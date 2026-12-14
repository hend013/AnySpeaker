## What’s new in AnySpeaker 1.13.0

- Pick **Auto**, **Video**, **Music** or **Smooth** on your phone before tapping **Play**. To customise the connection, audio or buffer, tap the gear and open **Advanced playback**.
- Find **Playback diagnostics** in the phone’s **Settings** menu and **Open diagnostics folder** in the desktop **Settings** menu. Sharing starts off.
- Click the tray or menu bar icon to bring AnySpeaker back to the front without interrupting playback. On GNOME, sign out and back in after upgrading the top bar extension.
- The desktop **Stop** button appears when a listener connects. The phone shows **Cancel** while connecting and **Stop** once connected.
- On Linux, open the GTK app’s **Settings** gear to find **Advanced capture**, the version number, the GitHub project and the uninstaller. Choose **Check for updates** to download and verify a newer release before restarting. Private releases require a signed-in GitHub CLI.
- The optional Linux firewall helper now supports nftables and iptables. Run `~/.local/bin/anyspeaker-firewall PHONE_IP` to preview rules for one device. Installing or updating AnySpeaker leaves firewall settings unchanged.

## Choose your computer

- **Windows x64** — Open **AnySpeaker-windows-x64-setup.exe**, choose **Install**, then **Finish** to start. Find it again in Start.
- **Mac** — Open **AnySpeaker-macos-universal.dmg**, drag **AnySpeaker** to **Applications**, then open it there. Requires macOS 14.6 or later on Apple silicon or Intel.
- **Linux x64** — Extract **AnySpeaker-linux-x64.tar.gz**. Run **install.sh** in the extracted folder to install and open the app. In a terminal, use `bash install.sh`. For portable use, run `./anyspeaker`.

You can listen on any device with speakers, a web browser and a way to scan QR codes. Connect both devices to the same trusted network, scan the QR code and select **Play** in the browser. Keep the link private. On Mac, allow local network and system audio access when prompted.

These are early builds. Windows has no publisher signature and the Mac app is locally signed without Apple notarization. Your system may warn or block the app. Native audio playback on Windows and Mac still needs testing.

## Remove AnySpeaker

In the Linux GTK app, choose **Settings → Uninstall AnySpeaker**. You can also quit the app and open **Uninstall AnySpeaker** in the applications menu. On Windows, quit the app and choose **Settings → Apps → AnySpeaker → Uninstall**. On Mac, quit the app and move it to the Trash. For a portable copy, delete the extracted folder.

Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
