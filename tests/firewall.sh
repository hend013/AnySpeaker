#!/usr/bin/env bash
# Supply the preview tool with a local fixture. No network or privilege needed.
set -euo pipefail
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cat >"$temp/ip" <<'SCRIPT'
#!/bin/bash
echo "$4 ${VIA:-}dev ${NIC:-wlan0} src ${ADDR:-192.168.1.8} uid 1000"
SCRIPT
cat >"$temp/firewall-cmd" <<'SCRIPT'
#!/bin/bash
[[ $1 == --get-zone-of-interface=wlan0 ]] || exit 1
echo home
SCRIPT
cat >"$temp/ufw" <<'SCRIPT'
#!/bin/bash
exit 1
SCRIPT
chmod +x "$temp/"*
export PATH="$temp:$PATH"
out=$(bash packaging/linux/firewall-linux.sh 192.168.1.9)
for proto in tcp udp; do
    grep -q "allow in on wlan0 proto $proto from 192.168.1.9 to 192.168.1.8 port 8090" <<<"$out"
    grep -q "protocol=\"$proto\" accept' --timeout=1h" <<<"$out"
done
grep -q 'sudo ufw delete' <<<"$out"
grep -q -- '--zone=home --remove-rich-rule' <<<"$out"
reject() {
    if bash packaging/linux/firewall-linux.sh "$1" >/dev/null 2>&1; then
        echo "Unexpected firewall preview for $1" >&2
        exit 1
    fi
}
for address in 0.0.0.0 8.8.8.8 127.0.0.1 192.168.1.8 192.168.1.256 '192.168.1.1;ls'; do
    reject "$address"
done
NIC=tun0 reject 192.168.1.9
VIA='via 192.168.1.1 ' reject 10.0.0.1
ADDR=203.0.113.5 reject 192.168.1.9
echo "Linux firewall previews passed"
