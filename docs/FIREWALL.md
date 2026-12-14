# Connecting a device to AnySpeaker

Connect your Linux computer and your listening device to the same trusted local network. Wi-Fi and Ethernet both work. Start AnySpeaker on your computer and scan the QR code with the other device. Try playback before changing any rules.

Open **Settings → Connection help** in AnySpeaker. It shows the listening address without the private link. Check that the address belongs to the computer’s Wi-Fi or Ethernet connection on the phone’s network. The request indicator changes when the app receives a request for this launch’s private player page. A request can come from another browser or a link preview. It does not prove audio has connected.

Pairing, audio, controls and optional diagnostics stay on your network. Keep the link private. Anyone on your network with the link could listen to your computer’s audio until you close AnySpeaker.

| What you want to do | Inbound traffic to the computer |
| --- | --- |
| Pair, open the browser player, control playback, use Adaptive audio | TCP 8090 |
| Use WebRTC audio | TCP 8090 plus UDP 8090 |

The app binds to a private IPv4 address. The UDP listener runs only during WebRTC. The receiving device chooses its own source ports. AnySpeaker needs no external relay, inbound public access, router port forwarding or wide range of media ports. Keep the firewall enabled. The pairing page, controls and Adaptive audio use unencrypted HTTP and WebSocket, so use only a network you trust.

**If the page opens but WebRTC stalls**, choose **Adaptive**, then select **Play**. That keeps audio on the existing TCP connection. If the page cannot open, first check the latest QR code, the address in the link and whether guest Wi-Fi, client isolation or a VPN separates the devices. A desktop firewall exception cannot fix an isolated Wi-Fi network. Treat managed networks as managed by their administrator.

## Linux

The helper ships with the Linux archive. AppImage and Flatpak users can also run it from the extracted archive on the host. All formats use the same ports.

Installing, updating or opening AnySpeaker leaves your firewall alone. If pairing is blocked, **preview** the options as your desktop user. Replace `192.168.1.42` with the receiving device’s private IPv4 address.

```bash
~/.local/bin/anyspeaker-firewall 192.168.1.42
```

From the extracted archive, use `bash support/firewall-linux.sh 192.168.1.42`. In the source tree, use `bash packaging/linux/firewall-linux.sh 192.168.1.42`. The preview uses `ip` to find the direct Wi-Fi or Ethernet route. It needs no administrator access and changes nothing.

1. Check the computer address against the QR link and confirm the interface.
2. Use **only the firewall that manages your machine**. Several tools can be installed together. If UFW or firewalld manages your rules, use its section even if `nft` or `iptables` is present.
3. Check for existing access. Copy **Add** for TCP 8090 only if the page cannot open. If the page already works, you can skip TCP. Add UDP 8090 separately if you need WebRTC.
4. Keep the matching **Undo** command for each rule you add. Run it before uninstalling, changing networks or replacing an old address. Closing the app closes its listeners but leaves firewall rules in place.

### Native nftables and iptables

The preview prints separate `--install` and `--remove` commands. Run the helper as your regular user. It uses `sudo` for the selected firewall commands. Each rule matches one receiving device, computer address, interface and protocol. Installation checks the route again. Undo uses the original addresses, so it also works after a DHCP change.

- **[nftables](https://netfilter.org/projects/nftables/manpage.html)** — Check `sudo nft -a list ruleset` for an existing `type filter hook input` chain in the `inet` or `ip` family. The preview assumes `inet filter input`. For a different chain, add `--nft-chain FAMILY TABLE CHAIN` to the preview, as shown below. Undo looks up the current handle of the exact tagged rule.
- **[iptables](https://man7.org/linux/man-pages/man8/iptables.8.html)** — Check `sudo iptables -S INPUT`. The helper uses the IPv4 filter table’s INPUT chain with whichever backend your `iptables` command selects, including iptables-nft and iptables-legacy. Undo matches the full rule, including its AnySpeaker comment.

For example, preview rules for the `incoming` chain of the `home` table in the `ip` family with

```bash
~/.local/bin/anyspeaker-firewall 192.168.1.42 --nft-chain ip home incoming
```

The helper changes the running rules only. It doesn’t create tables or chains, save firewall configuration or enable services. A reload or reboot can remove these rules. It appends to the chain or inserts before a final plain drop or reject. Earlier restrictions and [other input chains](https://wiki.nftables.org/wiki-nftables/index.php/Configuring_chains#Base_chain_priority) can still block traffic. If your policy is more complex, use your firewall’s own tools.

### UFW and firewalld

The helper prints commands for you to review and run manually.

- [UFW](https://manpages.ubuntu.com/manpages/bionic/man8/ufw.8.html) applies persistent rules on the selected interface. Check `sudo ufw status verbose` first. Only delete a rule you added.
- [firewalld](https://firewalld.org/documentation/man-pages/firewall-cmd.html) uses a [rich rule](https://firewalld.org/documentation/man-pages/firewalld.richlanguage.html) in the active interface zone. The suggested runtime rule expires after one hour. Use the matching removal command to end it sooner.

For another firewall, use the same device, interface, destination and port restrictions in its own management tool.
