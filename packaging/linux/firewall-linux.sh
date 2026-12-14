#!/usr/bin/env bash
# A phone address alone is always a preview. Only explicit actions use sudo.
set -euo pipefail
export LC_ALL=C
die() { printf '%s\n' "$1" >&2; exit 1; }
usage() {
    cat <<'HELP'
Preview: anyspeaker-firewall PHONE [--nft-chain FAMILY TABLE CHAIN]
Apply:   anyspeaker-firewall PHONE --install BACKEND PROTOCOL INTERFACE PC_IP [--nft-chain FAMILY TABLE CHAIN]
Undo:    anyspeaker-firewall PHONE --remove BACKEND PROTOCOL INTERFACE PC_IP [--nft-chain FAMILY TABLE CHAIN]

Run the preview first and copy the command for your active firewall.
BACKEND is nft or iptables. Choose tcp for pairing or udp for WebRTC.
The default nftables chain is inet filter input. FAMILY can be inet or ip.
UFW and firewalld commands are printed for manual review only.
HELP
}
[[ ${1:-} != --help && ${1:-} != -h ]] || { usage; exit; }
(( $# )) || { usage >&2; exit 1; }
phone=$1
shift
action=preview
backend=
if [[ ${1:-} == --install || ${1:-} == --remove ]]; then
    (( $# >= 5 )) || die 'Copy the full command from the preview, including the interface and PC address.'
    action=$1 backend=$2 protocol=$3 device=$4 local_ip=$5
    [[ $backend == nft || $backend == iptables ]] || die 'Choose nft or iptables.'
    [[ $protocol == tcp || $protocol == udp ]] || die 'Choose tcp or udp.'
    shift 5
fi
chain=(inet filter input)
if (( $# )); then
    [[ $# == 4 && $1 == --nft-chain && $backend != iptables ]] || die 'Unexpected arguments. See --help.'
    [[ $2 == inet || $2 == ip ]] && [[ $3 =~ ^[a-zA-Z_][a-zA-Z0-9_.-]*$ && $4 =~ ^[a-zA-Z_][a-zA-Z0-9_.-]*$ ]] ||
        die 'Choose an existing inet or ip filter input chain.'
    [[ $3 != firewalld ]] || die 'Use firewall-cmd for firewalld tables.'
    chain=("$2" "$3" "$4")
fi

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
# Undo uses the original scope even after disconnecting or changing networks.
if [[ $action != --remove ]]; then
    route=$(ip -4 route get "$phone") || die "No IPv4 route to that address."
    [[ $route != *" via "* && $route =~ ^"$phone"[[:space:]]+dev[[:space:]]+([^[:space:]]+) ]] ||
        die "The receiving device must be on a directly connected local network."
    nic=${BASH_REMATCH[1]}
    [[ $route =~ [[:space:]]src[[:space:]]+([^[:space:]]+) ]] || die "No local address for this route."
    addr=${BASH_REMATCH[1]}
    if [[ $action == preview ]]; then
        device=$nic local_ip=$addr
    elif [[ $device != "$nic" || $local_ip != "$addr" ]]; then
        die 'The route has changed. Run the preview again and check your pairing link.'
    fi
fi
[[ $device =~ ^(wl|en|eth)[a-zA-Z0-9_.-]+$ ]] || die "Choose a Wi-Fi or Ethernet network."
private_ipv4 "$local_ip" && [[ $phone != "$local_ip" ]] || die "Expected two distinct private addresses."

admin() {
    if (( EUID == 0 )); then "$@"; else sudo -- "$@"; fi
}

# Use the same arguments for previews, duplicate checks, installation and undo.
make_rule() {
    nft_rule="iifname \"$device\" ip saddr $phone ip daddr $local_ip $1 dport 8090 accept comment \"AnySpeaker\""
    ipt_rule=(-i "$device" -s "$phone" -d "$local_ip" -p "$1" --dport 8090 -m comment --comment AnySpeaker -j ACCEPT)
}

change_nft() {
    local listing line handle= input=false last= last_handle=
    listing=$(admin nft -n -a list chain "${chain[@]}" 2>&1) || die "$listing"
    [[ $listing != *'managed by iptables'* ]] || die 'Use iptables for an iptables-managed chain.'
    # Numeric output keeps the port stable even if /etc/services names it.
    while read -r line; do
        if [[ $line == 'type filter hook input priority '* ]]; then
            input=true
        fi
        [[ $line =~ ^(.+)' # handle '([0-9]+)$ ]] || continue
        last=${BASH_REMATCH[1]} last_handle=${BASH_REMATCH[2]}
        if [[ $last == "$nft_rule" ]]; then
            [[ -z $handle ]] || die 'Multiple matching rules. Review the chain manually.'
            handle=$last_handle
        fi
    done <<<"$listing"
    [[ $input == true ]] || die 'Select an existing nftables filter chain with hook input.'
    if [[ $action == --remove ]]; then
        [[ -n $handle ]] || { echo 'No matching AnySpeaker rule.'; return; }
        admin nft delete rule "${chain[@]}" handle "$handle"
    else
        [[ -z $handle ]] || { echo 'AnySpeaker rule already present.'; return; }
        # Preserve earlier policy rules, including targeted blocks.
        if [[ $last == drop || $last == reject || $last == 'reject with '* ]]; then
            admin nft insert rule "${chain[@]}" handle "$last_handle" "$nft_rule"
        else
            admin nft add rule "${chain[@]}" "$nft_rule"
        fi
    fi
}

change_iptables() {
    local listing line count=0 last= present=false
    listing=$(admin iptables -w 5 -S INPUT) || die 'Could not inspect the iptables INPUT chain.'
    if admin iptables -w 5 -C INPUT "${ipt_rule[@]}" 2>/dev/null; then
        present=true
    elif (( $? != 1 )); then
        die 'Could not check the iptables rule.'
    fi
    if [[ $action == --remove ]]; then
        [[ $present == true ]] || { echo 'No matching AnySpeaker rule.'; return; }
        admin iptables -w 5 -D INPUT "${ipt_rule[@]}"
    else
        [[ $present == false ]] || { echo 'AnySpeaker rule already present.'; return; }
        [[ $listing != *' -j ufw-'* && $listing != *' -j INPUT_ZONES'* ]] ||
            die 'Use UFW or firewalld to manage this chain.'
        while IFS= read -r line; do
            [[ $line == '-A INPUT '* ]] || continue
            ((count+=1))
            last=$line
        done <<<"$listing"
        if [[ $last == '-A INPUT -j DROP' || $last == '-A INPUT -j REJECT' || $last == '-A INPUT -j REJECT --reject-with '* ]]; then
            admin iptables -w 5 -I INPUT "$count" "${ipt_rule[@]}"
        else
            admin iptables -w 5 -A INPUT "${ipt_rule[@]}"
        fi
    fi
}

if [[ $action != preview ]]; then
    command -v "$backend" >/dev/null || die "$backend is unavailable."
    make_rule "$protocol"
    echo "$action $backend rule for $phone to $local_ip via $device on $protocol 8090"
    if [[ $backend == nft ]]; then change_nft; else change_iptables; fi
    exit
fi

printf 'Review only. No changes made. Match %s to the IP in your pairing link.\n' "$local_ip"
printf 'Use only your active firewall. TCP 8090 is for pairing and Adaptive. UDP 8090 is optional for WebRTC.\n'
found=false
if command -v ufw >/dev/null; then
    found=true
    printf '\nIf UFW is active, check existing rules with sudo ufw status verbose.\n'
    for proto in tcp udp; do
        rule="allow in on $device proto $proto from $phone to $local_ip port 8090"
        printf "  Add     sudo ufw %s comment 'AnySpeaker'\n" "$rule"
        printf "  Undo    sudo ufw delete %s\n" "$rule"
    done
fi
if command -v firewall-cmd >/dev/null; then
    zone=$(firewall-cmd --get-zone-of-interface="$device" 2>/dev/null || true)
    if [[ $zone =~ ^[a-zA-Z0-9_-]+$ ]]; then
        found=true
        printf '\nIf firewalld is active, these temporary rules last one hour in zone %s.\n' "$zone"
        for proto in tcp udp; do
            rule="rule family=\"ipv4\" source address=\"$phone\" destination address=\"$local_ip\" port port=\"8090\" protocol=\"$proto\" accept"
            printf "\n  Add     sudo firewall-cmd --zone=%s --add-rich-rule='%s' --timeout=1h\n" "$zone" "$rule"
            printf "  Undo    sudo firewall-cmd --zone=%s --remove-rich-rule='%s'\n" "$zone" "$rule"
        done
    else
        printf '\nSkipping firewalld. No active zone identified for %s.\n' "$device"
    fi
fi
for tool in nft iptables; do
    command -v "$tool" >/dev/null || continue
    found=true
    extra=
    if [[ $tool == nft ]]; then
        extra=" --nft-chain ${chain[*]}"
        printf '\nNative nftables only. Check the input chain with sudo nft -n -a list chain %s\n' "${chain[*]}"
    else
        printf '\nDirect iptables only. Check existing rules with sudo iptables -S INPUT\n'
    fi
    for proto in tcp udp; do
        make_rule "$proto"
        if [[ $tool == nft ]]; then
            printf '  Rule    %s\n' "$nft_rule"
        else
            printf '  Rule    INPUT %s\n' "${ipt_rule[*]}"
        fi
        args="$tool $proto $device $local_ip$extra"
        printf '  Add     bash %q %s --install %s\n' "$0" "$phone" "$args"
        printf '  Undo    bash %q %s --remove %s\n' "$0" "$phone" "$args"
    done
done
if [[ $found == false ]]; then
    printf 'Use your active firewall manager. Allow only %s to %s on %s for TCP 8090 and optionally UDP 8090.\n' "$phone" "$local_ip" "$device"
fi
