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

# A source checkout installs the developer's GTK binary without starting it.
# The download installs the same launcher and runtime used when opened directly.
support=.
linux=packaging/linux
binary=target/release/anyspeaker
start=false
if [[ -d support ]]; then
    support=support
    linux=support
    start=true
fi
gnome=$linux/gnome
panel_icon=$support/assets/anyspeaker-panel.png
desktop=auto
dash=auto
usage='Run bash install.sh [--no-start] [--desktop|--no-desktop] [--dash|--no-dash] to install for your account.'
for option in "$@"; do
    case "$option" in
        --no-start) start=false ;;
        --desktop) desktop=yes ;;
        --no-desktop) desktop=no ;;
        --dash) dash=yes ;;
        --no-dash) dash=no ;;
        -h|--help) echo "$usage"; exit ;;
        *) fail "$usage" ;;
    esac
done
(( EUID != 0 )) || fail "Run the installer as your desktop user without sudo."
[[ -f uninstall.sh ]] || fail "Keep uninstall.sh next to install.sh."
[[ -f "$linux/firewall-linux.sh" ]] || fail "Keep the firewall helper in $linux/."
[[ -f "$linux/shortcuts.sh" ]] || fail "Keep the shortcuts helper in $linux/."
source "$linux/shortcuts.sh"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
state="${XDG_STATE_HOME:-$HOME/.local/state}"
[[ $HOME == /* && $data == /* && $state == /* ]] || fail 'Use absolute paths for your home, data and state folders.'
bin="$HOME/.local/bin/anyspeaker"
apps="$data/applications"
icons="$data/icons/hicolor"
launcher="$apps/anyspeaker.desktop"
receipt="$data/anyspeaker/installed.sha256"
runtime="$data/anyspeaker/runtime"
for exe in /proc/[0-9]*/exe; do
    if [[ "$exe" -ef "$bin" || "$exe" -ef "$runtime/libexec/anyspeaker" ||
          "$exe" -ef ./runtime/libexec/anyspeaker ]]; then
        fail "Close AnySpeaker to restore your audio, then run the installer again."
    fi
done
for folder in "$data/anyspeaker" "$data/anyspeaker/gnome"; do
    [[ ! -L $folder ]] || fail "Move the symbolic link at $folder before installing."
done
mkdir -p "$data/anyspeaker"
stage=$(mktemp -d "$data/anyspeaker/.install.XXXXXX")
committed=false
activated=false
cleanup() {
    if [[ $committed == false ]]; then
        if [[ $activated == true ]]; then
            mv -T -- "$runtime" "$stage/failed"
        fi
        if [[ -d $stage/previous ]]; then
            mv -T -- "$stage/previous" "$runtime"
        fi
    fi
    rm -rf -- "$stage"
}
trap cleanup EXIT

# Stage and verify the entire tree before replacing any installed files.
# ZIP extractors sometimes drop the executable bits.
if [[ $support != . ]]; then
    incomplete='Extract the entire AnySpeaker archive into an empty folder before installing.'
    [[ -f ./anyspeaker && -f support/runtime.sha256 && -f $panel_icon &&
       -f $gnome/extension.js && -f $gnome/metadata.json && -f runtime/libexec/anyspeaker &&
       -f runtime/bin/pactl && -f runtime/bin/timeout ]] || fail "$incomplete"
    cp -R -- runtime "$stage/runtime"
    special=$(find "$stage/runtime" ! -type d ! -type f -print -quit)
    [[ -z $special ]] || fail "$incomplete"
    (cd "$stage" && find runtime -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum --) |
        cmp -s - support/runtime.sha256 || fail "$incomplete"
    chmod +x "$stage"/runtime/{libexec,bin}/*
    binary="$stage/anyspeaker"
    install -m 755 ./anyspeaker "$binary"
else
    [[ -x $binary ]] || fail "Missing $binary. Build the app or download the Linux archive."
    for tool in pactl timeout gst-inspect-1.0; do
        command -v "$tool" >/dev/null || fail "Missing $tool. See docs/CONTRIBUTING.md."
    done
    for plugin in pipewiresrc pulsesrc appsink spectrum volume equalizer-10bands opusenc adpcmenc flacenc; do
        gst-inspect-1.0 "$plugin" >/dev/null || fail "Missing GStreamer plugin $plugin."
    done
fi
"$binary" --install-icons "$stage/icons" || fail "Could not start AnySpeaker to prepare the desktop icons."

# Retire obsolete libraries on upgrades, including switches to a source build.
# Never replace a directory containing unrecognised files or links.
if [[ -e $runtime || -L $runtime ]]; then
    changed="The installed runtime contains unrecognised files. Move $runtime aside before installing."
    [[ -d $runtime && ! -L $runtime && -f $receipt && ! -L $receipt ]] || fail "$changed"
    special=$(find "$runtime" ! -type d ! -type f -print -quit)
    [[ -z $special ]] || fail "$changed"
    find "$runtime" -type f -exec sha256sum -- {} + > "$stage/current"
    if [[ -s $stage/current ]]; then
        grep -Fxf "$receipt" "$stage/current" | cmp -s - "$stage/current" || fail "$changed"
    fi
fi

mkdir -p "$apps" "$(dirname "$bin")"
put() {
    local temp
    mkdir -p "$(dirname "$3")"
    temp=$(mktemp "$3.XXXXXX")
    install -m "$1" "$2" "$temp"
    mv -T -- "$temp" "$3"
    sha256sum -- "$3" >> "$stage/installed"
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
for size in 16 24 32 48 64 96 128 256 512; do
    icon="${size}x${size}/apps/anyspeaker.png"
    put 644 "$stage/icons/$icon" "$icons/$icon"
done
put 755 uninstall.sh "$bin-uninstall"
put 755 "$linux/firewall-linux.sh" "$bin-firewall"
put 644 "$stage/launcher" "$launcher"
# Keep the assets for repairing shortcuts from the app after the archive moves.
put 644 "$linux/shortcuts.sh" "$data/anyspeaker/shortcuts.sh"
put 644 "$gnome/extension.js" "$data/anyspeaker/gnome/extension.js"
put 644 "$gnome/metadata.json" "$data/anyspeaker/gnome/metadata.json"
put 644 "$panel_icon" "$data/anyspeaker/gnome/anyspeaker.png"

# Upgrade earlier installations. Only retire recognised files, leaving
# customised launchers, binaries and artwork intact.
old_uninstaller="$apps/anyspeaker-uninstall.desktop"
if [[ -f $old_uninstaller && ! -L $old_uninstaller && -f $receipt && ! -L $receipt ]] &&
   grep -Fxq -- "$(sha256sum -- "$old_uninstaller")" "$receipt"; then
    rm -- "$old_uninstaller"
fi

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
install_shortcuts "$launcher" "$data/anyspeaker" "$gnome" "$panel_icon" "$desktop" "$dash"
if [[ -d $runtime ]]; then
    mv -T -- "$runtime" "$stage/previous"
fi
if [[ -d $stage/runtime ]]; then
    mv -T -- "$stage/runtime" "$runtime"
    activated=true
    find "$runtime" -type f -exec sha256sum -- {} + >> "$stage/installed"
fi
put 755 "$binary" "$bin"
sort -u "$stage/installed" > "$stage/receipt"
mv -T -- "$stage/receipt" "$receipt"
committed=true
echo 'Installed. Find AnySpeaker in your applications menu.'
echo 'For pairing or WebRTC issues, choose Settings → Set up firewall.'
echo 'For one device, preview rules with ~/.local/bin/anyspeaker-firewall PHONE_IPV4.'
if [[ $start == true && -n ${DISPLAY:-}${WAYLAND_DISPLAY:-} ]]; then
    (cd -- "$HOME" && exec nohup "$bin") </dev/null >/dev/null 2>&1 &
fi
