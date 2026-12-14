#!/usr/bin/env bash
# Run real firewall tools only in a disposable network and user namespace.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
unshare --user --map-root-user --net -- bash -euo pipefail <<'ISOLATED'
# The filesystem is shared. Give legacy iptables a private lock as well.
lock=$(mktemp)
trap 'rm -f -- "$lock"' EXIT
export XTABLES_LOCKFILE="$lock"
ip link add enp2s0 type dummy
ip link set enp2s0 up
ip addr add 192.168.1.8/24 dev enp2s0
change() {
    bash packaging/linux/firewall-linux.sh 192.168.1.42 "$1" "$2" "$3" enp2s0 192.168.1.8 "${@:4}"
}

# Stick to the selected input chain, even with a second table in another family.
for chain in 'inet filter input' 'ip home incoming'; do
    read -r family table name <<<"$chain"
    nft add table "$family" "$table"
    nft "add chain $chain { type filter hook input priority filter; policy drop; }"
    nft "add rule $chain ip saddr 192.168.1.23 drop"
    if [[ $family == inet ]]; then
        nft "add rule $chain reject with icmpx type admin-prohibited"
    fi
    before=$(nft -na list ruleset)
    for proto in tcp tcp udp; do
        change --install nft "$proto" --nft-chain "$family" "$table" "$name"
    done
    rules=$(nft -na list chain "$family" "$table" "$name")
    [[ $(grep -c 'comment "AnySpeaker"' <<<"$rules") == 2 ]]
    [[ $rules == *'192.168.1.23 drop'*'tcp dport 8090 accept'*'udp dport 8090 accept'* ]]
    if [[ $family == inet ]]; then
        [[ $rules == *'udp dport 8090 accept'*'reject'* ]]
    fi
    for proto in tcp tcp udp; do
        change --remove nft "$proto" --nft-chain "$family" "$table" "$name"
    done
    [[ $(nft -na list ruleset) == "$before" ]]
done

iptables -A INPUT -s 192.168.1.23 -j DROP
iptables -A INPUT -j REJECT
before=$(iptables -S)
for proto in tcp tcp udp; do change --install iptables "$proto"; done
rules=$(iptables -S INPUT)
[[ $(grep -c 'AnySpeaker' <<<"$rules") == 2 ]]
[[ $rules == *'192.168.1.23/32 -j DROP'*'-p tcp'*'-p udp'*'-j REJECT'* ]]
ip link delete enp2s0
for proto in tcp tcp udp; do change --remove iptables "$proto"; done
[[ $(iptables -S) == "$before" ]]
echo "Isolated nftables and iptables installation and removal passed."
ISOLATED
