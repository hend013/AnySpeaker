#!/usr/bin/env bash
# Run on the desktop, never from inside the Flatpak sandbox.
set -euo pipefail
fail() { printf '%s\n' "$1" >&2; exit 1; }
(( EUID != 0 )) || fail 'Set up shortcuts as your desktop user without sudo.'
[[ ! -f /.flatpak-info ]] || fail 'Run this command in a terminal on your desktop.'
action=${1:-}
[[ $action == install || $action == remove ]] || fail 'Choose install or remove.'
support=$(cd -- "$(dirname -- "$0")" && pwd -P)
prefix=${support%/share/anyspeaker}
data=${XDG_DATA_HOME:-$HOME/.local/share}
[[ $data == /* && $HOME == /* ]] || fail 'Use absolute paths for your home and data folders.'
source "$support/shortcuts.sh"

id=io.github.hend013.AnySpeaker
icon=
if [[ -f $prefix/share/applications/$id.AppImage.desktop ]]; then
    id+=.AppImage
    folder=$data/anyspeaker-appimage
    launcher=$data/applications/$id.desktop
    icon=icons/hicolor/256x256/apps/$id.png
else
    folder=$data/anyspeaker-flatpak
    # The installed export has a host-side Exec line. The original under
    # files/share is only usable inside the sandbox.
    launcher=$prefix/../export/share/applications/$id.desktop
fi
[[ ! -L $folder ]] || fail "Move the symbolic link at $folder before changing shortcuts."
receipt=$folder/launcher.sha256
refresh_menu() {
    if [[ -d $data/icons/hicolor ]]; then touch "$data/icons/hicolor"; fi
    if command -v update-desktop-database >/dev/null && [[ -d $data/applications ]]; then
        update-desktop-database "$data/applications" || echo 'Launcher cache refresh skipped.'
    fi
}

if [[ $action == remove ]]; then
    [[ -d $folder ]] || { echo 'No shortcuts to remove.'; exit 0; }
    uninstall_shortcuts "$launcher" "$folder"
    if [[ -n $icon ]]; then
        for file in "$launcher" "$data/$icon"; do
            if _shortcut_owned "$file" "$receipt"; then
                rm -- "$file"
            elif [[ -e $file || -L $file ]]; then
                echo "Kept modified file $file"
            fi
        done
        if [[ -f $receipt && ! -L $receipt ]]; then rm -- "$receipt"; fi
        refresh_menu
    fi
    rmdir --ignore-fail-on-non-empty -- "$folder" 2>/dev/null || true
    echo 'Removed AnySpeaker shortcuts.'
    exit 0
fi

if [[ -n $icon ]]; then
    image=${2:-}
    [[ $image == /* && -f $image && -x $image && $image != *[[:cntrl:]]* ]] ||
        fail 'Choose a permanent location for the executable AppImage and open it there.'
    for file in "$launcher" "$data/$icon"; do
        if [[ -e $file || -L $file ]] && ! _shortcut_owned "$file" "$receipt"; then
            fail "Another launcher or icon already exists. Kept $file"
        fi
    done
    mkdir -p "$folder" "$data/applications" "$data/${icon%/*}"
    temp=$(mktemp -d "$folder/.install.XXXXXX")
    trap 'rm -rf -- "$temp"' EXIT
    command=$(desktop_exec "$image")
    if [[ ! -r /dev/fuse || ! -w /dev/fuse || -n ${APPIMAGE_EXTRACT_AND_RUN:-} ]]; then
        command+=' --appimage-extract-and-run'
    fi
    while IFS= read -r line; do
        if [[ $line == Exec=* ]]; then line="Exec=$command"; fi
        printf '%s\n' "$line"
    done < "$prefix/share/applications/$id.desktop" > "$temp/launcher"
    install -m 644 "$prefix/share/$icon" "$temp/icon"
    mv -T -- "$temp/icon" "$data/$icon"
    mv -T -- "$temp/launcher" "$launcher"
    sha256sum -- "$launcher" "$data/$icon" > "$temp/receipt"
    mv -T -- "$temp/receipt" "$receipt"
    refresh_menu
elif [[ ! -f $launcher ]] || ! grep -Eq '^Exec=([^ ]*/)?flatpak run ' "$launcher"; then
    fail 'Install the Flatpak first and run this command on your desktop.'
fi
mkdir -p "$folder"
install_shortcuts "$launcher" "$folder" "$support/gnome" "$support/assets/anyspeaker-panel.png" yes yes
echo 'Find AnySpeaker in your applications menu.'
