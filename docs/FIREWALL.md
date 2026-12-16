# Connecting a device to AnySpeaker

Connect your Linux computer and your listening device to the same trusted local network. Wi-Fi and Ethernet both work. Start AnySpeaker on your computer and scan the QR code with the other device. Try playback before changing any rules.

Open **Settings → Set up firewall…** to check the listening address and connection status. The address should belong to the computer’s Wi-Fi or Ethernet connection on the phone’s network. The dialog shows whether the app has received a request for this launch’s private player page. A request can come from another browser or a link preview. It does not prove audio has connected.

Pairing, audio, controls and optional diagnostics stay on your network. Keep the link private. Anyone on your network with the link could listen to your computer’s audio until you close AnySpeaker.

| What you want to do | Inbound traffic to the computer |
| --- | --- |
| Pair, open the browser player, control playback, use Adaptive audio | TCP 8090 |
| Use WebRTC audio | TCP 8090 plus UDP 8090 |

The app binds to a private IPv4 address. All WebRTC connections share UDP 8090. The UDP socket opens for the first WebRTC listener and closes when the last one leaves. Each receiving device chooses its own source port. If you use device-specific firewall rules, check each device separately. AnySpeaker needs no external relay, inbound public access, router port forwarding or wide range of media ports. Now-playing details and cover previews use the existing local connection. Sharing is on by default, so the PC may make outbound HTTPS requests for online covers during playback. No extra inbound rule is needed. Keep the firewall enabled. The pairing page, controls and Adaptive audio use unencrypted HTTP and WebSocket, so use only a network you trust.

**If the page opens but WebRTC stalls**, choose **Adaptive**. If the stream has stopped, select **Start Stream**. That keeps audio on the existing TCP connection. If the page cannot open, first check the latest QR code, the address in the link and whether guest Wi-Fi, client isolation or a VPN separates the devices. A desktop firewall exception cannot fix an isolated Wi-Fi network. Avoid public networks and leave managed networks to their administrator.

## Linux

### How AnySpeaker detects a block

On a PC with UFW, the QR screen shows a hint only when the app detects restrictions that may affect pairing or WebRTC. A rule for one phone can still work. The app does not send test traffic to the internet.

If a WebRTC network check times out, the phone explains the switch to Adaptive. The Linux app looks for recent UDP 8090 blocks in the local kernel journal when the current user has access. It checks the interface and both addresses. A matching entry shows **UFW blocked UDP 8090** on the computer. Click the warning to review access. The app does not save these entries or send them to the phone.

Without matching evidence, the computer shows **WebRTC timed out**. A timeout alone cannot prove a firewall block. Flatpak has no access to the host journal.

### Set up access for the local subnet

Installing, updating, launching or removing AnySpeaker makes no automatic firewall changes.

1. Open **Settings → Set up firewall…** on the computer. If WebRTC has timed out, you can also click the desktop warning to open the same dialog.
2. Check the Wi-Fi or Ethernet interface, PC address and private subnet (`/16` to `/30`). The rules allow traffic from **every device on that subnet** to the displayed PC address. For just one listening device, use the [per-device helper](#allow-one-device).
3. Select TCP 8090 if the player page cannot open. Select UDP 8090 for WebRTC. If pairing already works, leave TCP unchecked.
4. Choose **Allow access** and approve the desktop authorisation prompt (polkit). Copy and save the undo commands after setup. In Flatpak, follow the manual steps below instead.

The desktop checks whether UFW or firewalld is active. UFW rules apply to the displayed interface. For firewalld, setup requires a zone dedicated to that interface and adds both runtime and permanent rules. AnySpeaker never enables or reloads the firewall.

**Rules persist after closing or removing AnySpeaker.** Another network with the same addressing may also match. Use your saved undo commands before changing networks or uninstalling. Only remove rules you added.

**Flatpak** cannot run host firewall commands. Follow the manual guide in the dialog. If you use UFW, you can copy the commands, review them and run them in a terminal on the host.

Existing streams keep using their current connection. After allowing UDP, select **Auto** again on the phone to retry WebRTC.

### Allow one device

The optional helper ships with the Linux ZIP and tar.gz. AppImage and Flatpak users can run it from the extracted folder on the host without installing another copy. The helper needs the host’s `ip` command.

**Preview** the options as your desktop user. Replace `192.168.1.42` with the receiving device’s private IPv4 address.

```bash
~/.local/bin/anyspeaker-firewall 192.168.1.42
```

From the extracted archive, use `bash support/firewall-linux.sh 192.168.1.42`. In the source tree, use `bash packaging/linux/firewall-linux.sh 192.168.1.42`. The preview finds the direct Wi-Fi or Ethernet route. It needs no administrator access and changes nothing.

1. Check the computer address against the QR link and confirm the interface.
2. Use **only the firewall that manages your machine**. Several tools can be installed together. If UFW or firewalld manages your rules, use its section even if `nft` or `iptables` is present.
3. Check for existing access. Copy **Add** for TCP 8090 only if the page cannot open. If the page already works, you can skip TCP. Add UDP 8090 separately if you need WebRTC.
4. Keep the matching **Undo** command for each rule you add. Run it before uninstalling, changing networks or replacing an old address. Closing the app closes its listeners but leaves firewall rules in place.

#### Native nftables and iptables

The preview prints separate `--install` and `--remove` commands. Run the helper as your regular user. It uses `sudo` for the selected firewall commands. Each rule matches one receiving device, computer address, interface and protocol. Installation checks the route again. Undo uses the original addresses, so it also works after a DHCP change.

- **[nftables](https://netfilter.org/projects/nftables/manpage.html)** — Check `sudo nft -a list ruleset` for an existing `type filter hook input` chain in the `inet` or `ip` family. The preview assumes `inet filter input`. For a different chain, add `--nft-chain FAMILY TABLE CHAIN` to the preview, as shown below. Undo looks up the current handle of the exact tagged rule.
- **[iptables](https://man7.org/linux/man-pages/man8/iptables.8.html)** — Check `sudo iptables -S INPUT`. The helper uses the IPv4 filter table’s INPUT chain with whichever backend your `iptables` command selects, including iptables-nft and iptables-legacy. Undo matches the full rule, including its AnySpeaker comment.

For example, preview rules for the `incoming` chain of the `home` table in the `ip` family with

```bash
~/.local/bin/anyspeaker-firewall 192.168.1.42 --nft-chain ip home incoming
```

The helper changes the running rules only. It doesn’t create tables or chains, save firewall configuration or enable services. A reload or reboot can remove these rules. It appends to the chain or inserts before a final plain drop or reject. Earlier restrictions and [other input chains](https://wiki.nftables.org/wiki-nftables/index.php/Configuring_chains#Base_chain_priority) can still block traffic. If your policy is more complex, use your firewall’s own tools.

#### UFW and firewalld

The helper prints commands for you to review and run manually.

- [UFW](https://manpages.ubuntu.com/manpages/bionic/man8/ufw.8.html) applies persistent rules on the selected interface. Check `sudo ufw status verbose` first. Only delete a rule you added.
- [firewalld](https://firewalld.org/documentation/man-pages/firewall-cmd.html) uses a [rich rule](https://firewalld.org/documentation/man-pages/firewalld.richlanguage.html) in the active interface zone. The suggested runtime rule expires after one hour. Use the matching removal command to end it sooner.

For another firewall, use the same device, interface, destination and port restrictions in its own management tool.
