## What’s new in AnySpeaker 1.15.0

- Open **Settings → Connection help** to see whether your computer received a request for the player page and find Linux firewall guidance.
- Both the GTK and portable apps offer Wi-Fi priority, live Adaptive network readings, more detailed opt-in diagnostics, update checks and uninstall options.
- AppImage and portable archive users can now select direct PipeWire capture with `pw-record`. Flatpak keeps its existing sandbox permissions.

After updating, reopen AnySpeaker and scan the new QR code.

## Choose a Linux package

The desktop app currently supports **Linux only**. Choose one x86-64 download for the computer playing the audio.

- **Archive** — Extract **AnySpeaker-linux-x64.tar.gz**. Run **install.sh** in the extracted folder to install and open the app. In a terminal, use `bash install.sh`. For portable use, run `./anyspeaker`.
- **AppImage** — Run `chmod +x AnySpeaker-linux-x64.AppImage` and open the file. Requires `pactl` and `parec`.
- **Flatpak** — Run `flatpak install --user ./AnySpeaker-linux-x64.flatpak` and open AnySpeaker from the applications menu.

Connect your phone or tablet to the same trusted network as your computer, scan the QR code and select **Play** in the browser. Sound switches to your device until you stop or disconnect.

Pairing, audio, playback controls and optional diagnostics stay on your local Wi-Fi or Ethernet network. Keep the link private.

## Remove AnySpeaker

Choose **Settings → Uninstall AnySpeaker** on your computer for removal options. For either installed Linux build, you can also quit the app and run `~/.local/bin/anyspeaker-uninstall`. For a portable copy, delete the extracted folder.

Delete the AppImage to remove it. For Flatpak, use `flatpak uninstall --user io.github.hend013.AnySpeaker`. Saved diagnostics and any firewall exceptions you added are left in place.

[Setup help](https://github.com/hend013/AnySpeaker#quick-start) · [Ko-fi](https://ko-fi.com/hendo13) · [Buy Me a Coffee](https://buymeacoffee.com/hendo13)
