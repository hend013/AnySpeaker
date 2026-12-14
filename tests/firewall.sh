#!/usr/bin/env bash
# Local fixtures only. Neither the host firewall nor sudo should be called.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
export LOG="$temp/log"
helper=packaging/linux/firewall-linux.sh
mkdir "$temp/bin"
cat >"$temp/bin/ip" <<'SCRIPT'
#!/bin/bash
[[ $1 == -4 && $2 == route && $3 == get && -z ${OFFLINE:-} ]] || exit 1
echo "$4 ${VIA:-}dev ${NIC:-wlan0} src ${ADDR:-192.168.1.8} uid 1000"
SCRIPT
cat >"$temp/bin/firewall-cmd" <<'SCRIPT'
#!/bin/bash
[[ $1 == --get-zone-of-interface=wlan0 && $# == 1 ]] || exit 1
echo "${ZONE:-home}"
SCRIPT
cat >"$temp/bin/sudo" <<'SCRIPT'
#!/bin/bash
echo "$*" >> "$LOG"
[[ $1 == -- && ( $2 == nft || $2 == iptables ) ]] || exit 1
shift
exec "$@"
SCRIPT
cat >"$temp/bin/nft" <<'SCRIPT'
#!/bin/bash
echo "nft $*" >> "$LOG"
if [[ $1 == -n ]]; then
    [[ $2 == -a && $3 == list && $4 == chain && $# == 7 ]] || exit 1
    echo "type filter hook ${HOOK:-input} priority 0; policy drop;"
    echo "${RULES:-}"
fi
SCRIPT
cat >"$temp/bin/iptables" <<'SCRIPT'
#!/bin/bash
echo "iptables $*" >> "$LOG"
[[ $1 == -w && $2 == 5 && $4 == INPUT ]] || exit 1
case $3 in
    -S) echo "${RULES:--P INPUT DROP}" ;;
    -C) exit "${CHECK:-1}" ;;
esac
SCRIPT
cat >"$temp/bin/ufw" <<'SCRIPT'
#!/bin/bash
echo "ufw $*" >> "$LOG"
exit 1
SCRIPT
chmod +x "$temp/bin/"*
export PATH="$temp/bin:$PATH"
phone=192.168.1.9
scope=(wlan0 192.168.1.8)
nft_rule='iifname "wlan0" ip saddr 192.168.1.9 ip daddr 192.168.1.8 tcp dport 8090 accept comment "AnySpeaker"'
ipt_rule='-i wlan0 -s 192.168.1.9 -d 192.168.1.8 -p tcp --dport 8090 -m comment --comment AnySpeaker -j ACCEPT'

out=$(bash "$helper" "$phone")
for proto in tcp udp; do
    grep -Fq "allow in on wlan0 proto $proto from 192.168.1.9 to 192.168.1.8 port 8090" <<<"$out"
    grep -Fq "protocol=\"$proto\" accept' --timeout=1h" <<<"$out"
    grep -Fq "${nft_rule/tcp/$proto}" <<<"$out"
    grep -Fq -- "${ipt_rule/tcp/$proto}" <<<"$out"
    for action in install remove; do
        grep -Fq "bash $helper $phone --$action nft $proto ${scope[*]} --nft-chain inet filter input" <<<"$out"
        grep -Fq "bash $helper $phone --$action iptables $proto ${scope[*]}" <<<"$out"
    done
done
grep -q 'sudo ufw delete' <<<"$out"
grep -q -- '--zone=home --remove-rich-rule' <<<"$out"
out=$(ZONE='no zone' bash "$helper" "$phone" --nft-chain ip home incoming)
[[ $out == *'--nft-chain ip home incoming'* && $out != *'--add-rich-rule'* ]]
[[ ! -e $LOG ]]

reject() {
    if bash "$helper" "$@" >/dev/null 2>&1; then
        echo "Unexpected firewall success for $*" >&2
        exit 1
    fi
}
for address in 0.0.0.0 8.8.8.8 127.0.0.1 192.168.1.8 192.168.1.256 192.168.1.09 '192.168.1.1;ls'; do
    reject "$address"
    reject "$address" --remove nft tcp "${scope[@]}"
done
NIC=tun0 reject "$phone"
VIA='via 192.168.1.1 ' reject 10.0.0.1
ADDR=203.0.113.5 reject "$phone"
reject "$phone" --install nft tcp
reject "$phone" --install nft all "${scope[@]}"
reject "$phone" --install ufw tcp "${scope[@]}"
reject "$phone" --install nft tcp "${scope[@]}" --nft-chain ip6 filter input
reject "$phone" --install nft tcp "${scope[@]}" --nft-chain inet 'filter;list ruleset' input
reject "$phone" --install nft tcp "${scope[@]}" --nft-chain inet firewalld filter_INPUT
reject "$phone" --remove iptables tcp wlan+ 192.168.1.8
reject "$phone" --remove iptables tcp wlan0 0.0.0.0
NIC=eth0 reject "$phone" --install nft tcp "${scope[@]}"
ADDR=192.168.1.10 reject "$phone" --install iptables tcp "${scope[@]}"
[[ ! -e $LOG ]]

# Count writes separately from privileged queries. A wrong chain or a
# matching comment on a different rule must never be enough for deletion.
writes() {
    grep -E '^(nft (add|insert|delete)|iptables -w 5 -[IAD]) ' "$LOG" || true
}
HOOK=forward reject "$phone" --install nft tcp "${scope[@]}"
RULES='Warning: table ip filter is managed by iptables-nft' reject "$phone" --install nft tcp "${scope[@]}"
RULES="$nft_rule # handle 7" bash "$helper" "$phone" --install nft tcp "${scope[@]}"
RULES="${nft_rule/tcp/udp} # handle 7" bash "$helper" "$phone" --remove nft tcp "${scope[@]}"
RULES="$nft_rule # handle 7"$'\n'"$nft_rule # handle 9" reject "$phone" --remove nft tcp "${scope[@]}"
CHECK=0 bash "$helper" "$phone" --install iptables tcp "${scope[@]}"
CHECK=2 reject "$phone" --install iptables tcp "${scope[@]}"
RULES='-A INPUT -j ufw-before-input' reject "$phone" --install iptables tcp "${scope[@]}"
bash "$helper" "$phone" --remove iptables tcp "${scope[@]}"
[[ -z $(writes) ]]

RULES='reject with icmpx 3 # handle 12' bash "$helper" "$phone" --install nft tcp "${scope[@]}" --nft-chain ip home incoming
[[ $(writes) == "nft insert rule ip home incoming handle 12 $nft_rule" ]]
: > "$LOG"
OFFLINE=1 RULES="$nft_rule # handle 27" bash "$helper" "$phone" --remove nft tcp "${scope[@]}"
[[ $(writes) == 'nft delete rule inet filter input handle 27' ]]
: > "$LOG"
bash "$helper" "$phone" --install nft udp "${scope[@]}"
[[ $(writes) == "nft add rule inet filter input ${nft_rule/tcp/udp}" ]]
: > "$LOG"
bash "$helper" "$phone" --install iptables tcp "${scope[@]}"
[[ $(writes) == "iptables -w 5 -A INPUT $ipt_rule" ]]
: > "$LOG"
RULES=$'-A INPUT -s 10.1.0.1 -j DROP\n-A INPUT -j REJECT' bash "$helper" "$phone" --install iptables udp "${scope[@]}"
[[ $(writes) == "iptables -w 5 -I INPUT 2 ${ipt_rule/tcp/udp}" ]]
: > "$LOG"
OFFLINE=1 CHECK=0 bash "$helper" "$phone" --remove iptables tcp "${scope[@]}"
[[ $(writes) == "iptables -w 5 -D INPUT $ipt_rule" ]]
echo "Linux firewall previews, scoped installation and removal passed."
