#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"

fail() {
    echo "$1" >&2
    if [[ $start == true && ! -t 2 && -n ${DISPLAY:-}${WAYLAND_DISPLAY:-} ]]; then
        if command -v zenity >/dev/null; then
            zenity --error --no-markup --title AnySpeaker --text "$1" || true
        elif command -v kdialog >/dev/null; then
            kdialog --title AnySpeaker --error "$1" || true
        fi
    fi
    exit 1
}

# The download includes two ready-to-run builds. A source checkout only
# installs the GTK binary built by the developer and never starts it.
support=.
linux=packaging/linux
gtk=target/release/anyspeaker
start=false
if [[ -d support ]]; then
    support=support
    linux=support
    gtk=support/anyspeaker-gtk
    start=true
fi
gnome=$linux/gnome
case "$*" in
    '') ;;
    --no-start) start=false ;;
    -h|--help) echo 'Run bash install.sh [--no-start] to install for your account.'; exit ;;
    *) fail 'Run bash install.sh or bash install.sh --no-start.' ;;
esac
(( EUID != 0 )) || fail "Run the installer as your desktop user without sudo."
[[ -f uninstall.sh ]] || fail "Keep uninstall.sh next to install.sh."
[[ -f "$linux/firewall-linux.sh" ]] || fail "Keep the firewall helper in $linux/."
if [[ $support != . ]]; then
    [[ -x ./anyspeaker && -f "$support/assets/anyspeaker.png" &&
       -f "$gnome/extension.js" && -f "$gnome/metadata.json" ]] ||
        fail "Extract the entire AnySpeaker archive before installing."
fi
data="${XDG_DATA_HOME:-$HOME/.local/share}"
state="${XDG_STATE_HOME:-$HOME/.local/state}"
[[ $HOME == /* && $data == /* && $state == /* ]] || fail 'Use absolute paths for your home, data and state folders.'
bin="$HOME/.local/bin/anyspeaker"
apps="$data/applications"
icons="$data/icons/hicolor"
launcher="$apps/anyspeaker.desktop"
receipt="$data/anyspeaker/installed.sha256"
for exe in /proc/[0-9]*/exe; do
    if [[ "$exe" -ef "$bin" || "$exe" -ef ./anyspeaker ]]; then
        fail "Close AnySpeaker to restore your audio, then run the installer again."
    fi
done
command -v pactl >/dev/null || fail 'Install the PulseAudio tools (pactl and parec) and run the installer again.'
command -v timeout >/dev/null || fail 'Install GNU coreutils and run the installer again.'
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

prepare_gtk() {
    local tool plugin
    [[ -x $gtk ]] || { echo "Missing $gtk. Build the app or download the Linux archive."; return 1; }
    for tool in ip qrencode gst-inspect-1.0; do
        command -v "$tool" >/dev/null || { echo "Missing $tool"; return 1; }
    done
    for plugin in pipewiresrc pulsesrc appsink spectrum volume equalizer-10bands opusenc rtpopuspay adpcmenc flacenc webrtcbin nicesrc nicesink; do
        gst-inspect-1.0 "$plugin" >/dev/null || { echo "Missing GStreamer plugin $plugin"; return 1; }
    done
    "$gtk" --install-icons "$stage/icons"
}

binary=$gtk
sizes=(16 24 32 48 64 96 128 256 512)
if ! prepare_gtk; then
    [[ $support != . ]] || fail 'Check the Linux build instructions in docs/CONTRIBUTING.md.'
    command -v parec >/dev/null || fail 'Install the PulseAudio tools (pactl and parec) and run the installer again.'
    echo "Installing the portable build with desktop shortcuts. GTK integration is unavailable."
    binary=./anyspeaker
    sizes=(512)
    install -Dm644 "$support/assets/anyspeaker.png" "$stage/icons/512x512/apps/anyspeaker.png"
fi

# Only the fixed set of files managed by the installer can be uninstalled.
# Keep checksums from earlier installs for optional icons and GNOME files.
mkdir -p "$apps" "$(dirname "$bin")" "$data/anyspeaker"
if [[ -f $receipt && ! -L $receipt ]]; then
    cp -- "$receipt" "$stage/installed"
fi
put() {
    local temp
    mkdir -p "$(dirname "$3")"
    temp=$(mktemp "$3.XXXXXX")
    install -m "$1" "$2" "$temp"
    mv -T -- "$temp" "$3"
    sha256sum -- "$3" >> "$stage/installed"
}

desktop_exec() {
    local command=$1
    # Quote the executable for the Exec parser, then the desktop file parser.
    command=${command//\\/\\\\}
    command=${command//\"/\\\"}
    command=${command//\$/\\\$}
    command=${command//\`/\\\`}
    command=${command//\\/\\\\}
    printf '"%s"' "${command//%/%%}"
}

desktop_entry() {
    cat <<EOF
[Desktop Entry]
Type=Application
Name=$1
Exec=$(desktop_exec "$HOME/.local/bin/$2")
Icon=$icons/512x512/apps/$2.png
StartupWMClass=$2
Terminal=false
Categories=AudioVideo;Audio;
Keywords=Rust;Audio;Phone;Stream;
EOF
}

desktop_entry AnySpeaker anyspeaker > "$stage/launcher"
terminal=true
if command -v zenity >/dev/null || command -v kdialog >/dev/null; then
    terminal=false
fi
cat > "$stage/uninstaller" <<EOF
[Desktop Entry]
Type=Application
Name=Uninstall AnySpeaker
Exec=$(desktop_exec "$bin-uninstall")
Icon=edit-delete
Terminal=$terminal
Categories=Settings;
EOF
for size in "${sizes[@]}"; do
    icon="${size}x${size}/apps/anyspeaker.png"
    put 644 "$stage/icons/$icon" "$icons/$icon"
done
put 755 "$binary" "$bin"
put 755 uninstall.sh "$bin-uninstall"
put 755 "$linux/firewall-linux.sh" "$bin-firewall"
put 644 "$stage/launcher" "$launcher"
put 644 "$stage/uninstaller" "$apps/anyspeaker-uninstall.desktop"

# Upgrade earlier installations. Only retire recognised files, leaving
# customised launchers, binaries and artwork intact.
matches_sha() {
    [[ -f "$1" && ! -L "$1" ]] && [[ "$(sha256sum < "$1")" == "$2  -" ]]
}
old=iphone-live
for file in "$apps/$old.desktop" "$apps/$old-rs.desktop"; do
    [[ -f "$file" && ! -L "$file" ]] || continue
    if cmp -s "$file" <(desktop_entry 'iPhone Live' "$old-rs") ||
       cmp -s "$file" <(desktop_entry 'iPhone Live (Rust)' "$old-rs") ||
       matches_sha "$file" d1cd5cd72b39ee51730d366d4095884525cf7503c3b1bdb26fe642910899991f; then
        rm -- "$file"
    else
        echo "Kept modified file $file"
    fi
done
if [[ ! -e "$apps/$old.desktop" && ! -L "$apps/$old.desktop" &&
      ! -e "$apps/$old-rs.desktop" && ! -L "$apps/$old-rs.desktop" ]]; then
    if matches_sha "$HOME/.local/bin/$old" 6d62613446c1c67804f2fd40196b3cfdc7056f2b66651bab7b0219339bb9c74d; then
        rm -- "$HOME/.local/bin/$old"
    fi
    if matches_sha "$HOME/.local/bin/$old-rs" 669c569ef898380167b5cb7590f88ca916d7dc4a80a1f807ef3087244f2fcd76; then
        rm -- "$HOME/.local/bin/$old-rs"
    fi
    # Check the old set independently of the new artwork. Leave incomplete
    # and customised sets untouched.
    old_icons=()
    for size in 16 24 32 48 64 96 128 256 512; do
        icon="$icons/${size}x${size}/apps/$old-rs.png"
        [[ -f "$icon" && ! -L "$icon" ]] && old_icons+=("$icon")
    done
    if [[ ${#old_icons[@]} == 9 ]] &&
       [[ "$(sha256sum "${old_icons[@]}" | cut -c1-64 | sha256sum)" == "974bfe4a99b0db8364251604baf877e2fe3075f4fb2ac3b3fbd8c9ab16a1539a  -" ]]; then
        rm -- "${old_icons[@]}"
    fi
fi
if [[ -d "$state/$old" && ! -L "$state/$old" && ! -e "$state/anyspeaker" && ! -L "$state/anyspeaker" ]]; then
    mv -nT -- "$state/$old" "$state/anyspeaker"
fi

touch "$icons"
if command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache --force --ignore-theme-index --quiet "$icons" || echo "Icon cache refresh skipped"
fi
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$apps" || echo "Launcher cache refresh skipped"
fi
if [[ ":${XDG_CURRENT_DESKTOP:-}:" == *:GNOME:* &&
      ! -L "$data/gnome-shell/extensions/anyspeaker@anyspeaker.local" ]]; then
    uuid=anyspeaker@anyspeaker.local
    extension="$data/gnome-shell/extensions/$uuid"
    first_install=false
    updated=false
    [[ -e "$extension/metadata.json" ]] || first_install=true
    cmp -s "$gnome/extension.js" "$extension/extension.js" || updated=true
    put 644 "$gnome/extension.js" "$extension/extension.js"
    put 644 "$gnome/metadata.json" "$extension/metadata.json"
    put 644 "$support/assets/anyspeaker.png" "$extension/anyspeaker.png"

    old_uuid="$old@$old.local"
    previous="$data/gnome-shell/extensions/$old_uuid"
    if [[ ! -L "$previous" ]] &&
       matches_sha "$previous/extension.js" 3394c0d08705da7ffe2b1b39782af9d07bb62464034d1410ea8490cc0bf5328b &&
       matches_sha "$previous/metadata.json" aba72349e5b8a5511711a06e97efa07b49bc20564db395a651f293119598745c &&
       matches_sha "$previous/$old.png" 834f6800f580b7f4b3261e706f6dbb9812b3b15101d32b45a1629347fc4c0126; then
        rm -- "$previous/extension.js" "$previous/metadata.json" "$previous/$old.png"
        rmdir --ignore-fail-on-non-empty -- "$previous"
    else
        old_uuid=""
    fi
    # Shell discovers new local extensions at login. Keep the user's choice
    # on upgrades, including a previously disabled top bar button.
    if [[ "$first_install" == true || -n "$old_uuid" ]]; then
        if gjs -c '
            const {Gio} = imports.gi;
            const prefs = new Gio.Settings({schema_id: "org.gnome.shell"});
            const [uuid, old] = ARGV;
            const disabled = prefs.get_strv("disabled-extensions");
            const enabled = prefs.get_strv("enabled-extensions");
            const blocked = disabled.includes(uuid) || disabled.includes(old) ||
                prefs.get_boolean("disable-user-extensions");
            if (old && disabled.includes(old))
                prefs.set_strv("disabled-extensions", [...new Set(disabled.map(id => id === old ? uuid : id))]);
            const next = enabled.filter(id => id !== old);
            if (!next.includes(uuid) && !blocked && (!old || enabled.includes(old)))
                next.push(uuid);
            if (!prefs.set_strv("enabled-extensions", next))
                imports.system.exit(1);
            Gio.Settings.sync();
            if (blocked || !next.includes(uuid))
                imports.system.exit(1);
        ' "$uuid" "$old_uuid"; then
            echo 'Sign out and back in once to load the AnySpeaker top bar button.'
        else
            echo 'After signing back in, enable AnySpeaker in GNOME Extensions for the top bar button.'
        fi
    elif [[ "$updated" == true ]]; then
        echo 'Sign out and back in once to load the updated AnySpeaker top bar button.'
    fi
fi
sort -u "$stage/installed" > "$stage/receipt"
mv -T -- "$stage/receipt" "$receipt"
echo 'Installed. Find AnySpeaker or Uninstall AnySpeaker in your applications menu.'
echo 'If pairing is blocked, preview firewall rules with ~/.local/bin/anyspeaker-firewall PHONE_IPV4.'
if [[ $start == true && -n ${DISPLAY:-}${WAYLAND_DISPLAY:-} ]]; then
    (cd -- "$HOME" && exec nohup "$bin") </dev/null >/dev/null 2>&1 &
fi
