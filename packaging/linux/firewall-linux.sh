#!/usr/bin/env bash
# Print commands for review. Never run a privileged command or change a rule.
set -euo pipefail
die() { printf '%s\n' "$1" >&2; exit 1; }
[[ $# == 1 ]] || die "Usage: bash firewall-linux.sh DEVICE_IPV4"
phone=$1

private_ipv4() {
    local octet
    [[ $1 =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]] || return 1
    local IFS=.
    for octet in $1; do
        [[ $octet == 0 || $octet != 0* ]] && (( octet <= 255 )) || return 1
    done
    [[ $1 =~ ^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.) ]]
}

private_ipv4 "$phone" || die "Supply the receiving device's private IPv4 address."
# A route lookup reads the local routing table without contacting the phone.
route=$(ip -4 route get "$phone") || die "No IPv4 route to that address."
[[ $route != *" via "* && $route =~ ^[^[:space:]]+[[:space:]]+dev[[:space:]]+([^[:space:]]+) ]] ||
    die "The receiving device must be on a directly connected local network."
device=${BASH_REMATCH[1]}
[[ $device =~ ^(wl|en|eth)[a-zA-Z0-9_.-]+$ ]] || die "Choose a Wi-Fi or Ethernet network."
[[ $route =~ [[:space:]]src[[:space:]]+([0-9.]+) ]] || die "No local address for this route."
local_ip=${BASH_REMATCH[1]}
private_ipv4 "$local_ip" && [[ $phone != "$local_ip" ]] || die "Expected two distinct private addresses."
printf 'Review only. No changes made. Match %s to the IP in your pairing link.\n' "$local_ip"
if command -v ufw >/dev/null; then
    printf '\nIf UFW is active, check existing rules with sudo ufw status verbose.\n'
    for proto in tcp udp; do
        rule="allow in on $device proto $proto from $phone to $local_ip port 8090"
        printf '\n%s (UDP is optional for WebRTC)\n' "$proto"
        printf "  Add     sudo ufw %s comment 'AnySpeaker'\n" "$rule"
        printf "  Undo    sudo ufw delete %s\n" "$rule"
    done
fi
if command -v firewall-cmd >/dev/null; then
    zone=$(firewall-cmd --get-zone-of-interface="$device" 2>/dev/null || true)
    [[ $zone =~ ^[a-zA-Z0-9_-]+$ ]] || die "Could not identify the active firewalld zone for $device."
    printf '\nIf firewalld is active, these temporary rules last one hour in zone %s.\n' "$zone"
    for proto in tcp udp; do
        rule="rule family=\"ipv4\" source address=\"$phone\" destination address=\"$local_ip\" port port=\"8090\" protocol=\"$proto\" accept"
        printf "\n  Add     sudo firewall-cmd --zone=%s --add-rich-rule='%s' --timeout=1h\n" "$zone" "$rule"
        printf "  Undo    sudo firewall-cmd --zone=%s --remove-rich-rule='%s'\n" "$zone" "$rule"
    done
fi
if ! command -v ufw >/dev/null && ! command -v firewall-cmd >/dev/null; then
    printf 'Use your active firewall manager. Allow only %s to %s on %s for TCP 8090 and optionally UDP 8090.\n' "$phone" "$local_ip" "$device"
fi
