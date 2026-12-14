#!/usr/bin/env bash
# Used by the GTK settings menu and available from the command line.
set -euo pipefail

data="${XDG_DATA_HOME:-$HOME/.local/share}"
receipt="$data/anyspeaker/installed.sha256"
bin="$HOME/.local/bin/anyspeaker"
apps="$data/applications"
icons="$data/icons/hicolor"
uuid=anyspeaker@anyspeaker.local
extension="$data/gnome-shell/extensions/$uuid"

dialog=
if [[ ${1:-} != --yes && ! -t 0 && -n ${DISPLAY:-}${WAYLAND_DISPLAY:-} ]]; then
    if command -v zenity >/dev/null; then
        dialog=zenity
    elif command -v kdialog >/dev/null; then
        dialog=kdialog
    fi
fi
message() {
    echo "$1"
    case $dialog in
        zenity) zenity --info --no-markup --title AnySpeaker --text "$1" || true ;;
        kdialog) kdialog --title AnySpeaker --msgbox "$1" || true ;;
    esac
}
confirm() {
    local prompt="Remove AnySpeaker and its launcher? Saved diagnostics and firewall settings will stay as they are."
    case $dialog in
        zenity) zenity --question --no-markup --title AnySpeaker --text "$prompt" --ok-label Remove --cancel-label Cancel ;;
        kdialog) kdialog --title AnySpeaker --yesno "$prompt" ;;
        *) echo "$prompt [y/N]"; read -r answer && [[ ${answer,,} == y || ${answer,,} == yes ]] ;;
    esac
}

case "$*" in
    ''|--yes) ;;
    -h|--help) echo 'Run bash uninstall.sh [--yes] to remove AnySpeaker from your account.'; exit ;;
    *) echo 'Run bash uninstall.sh or bash uninstall.sh --yes.' >&2; exit 1 ;;
esac
if (( EUID == 0 )); then
    message 'Run the uninstaller as your desktop user without sudo.'
    exit 1
fi
if [[ $HOME != /* || $data != /* ]]; then
    message 'Use absolute paths for your home and data folders.'
    exit 1
fi
if [[ ! -f $receipt || -L $receipt ]]; then
    if [[ -e $bin ]]; then
        message 'This copy has no installation record. Upgrade with bash install.sh --no-start first.'
        exit 1
    fi
    message 'AnySpeaker is already uninstalled. You can delete the extracted download.'
    exit 0
fi
for exe in /proc/[0-9]*/exe; do
    if [[ "$exe" -ef "$bin" ]]; then
        message 'Close AnySpeaker to restore your audio, then uninstall it.'
        exit 1
    fi
done
[[ ${1:-} == --yes ]] || confirm || exit 0

# Never use paths from the receipt as removal targets. Check both the path
# and the current bytes so a replaced binary or customised launcher survives.
owned() {
    [[ -f $1 && ! -L $1 ]] && grep -Fxq -- "$(sha256sum -- "$1")" "$receipt"
}
kept=false
remove_file() {
    if owned "$1"; then
        rm -- "$1"
    elif [[ -e $1 || -L $1 ]]; then
        echo "Kept unrecognised file $1"
        kept=true
    fi
}

if [[ ! -L $extension ]] && owned "$extension/extension.js" &&
   owned "$extension/metadata.json" && owned "$extension/anyspeaker.png"; then
    if command -v gjs >/dev/null; then
        gjs -c '
            const {Gio} = imports.gi;
            const prefs = new Gio.Settings({schema_id: "org.gnome.shell"});
            for (const key of ["enabled-extensions", "disabled-extensions"]) {
                const list = prefs.get_strv(key);
                if (list.includes(ARGV[0]))
                    prefs.set_strv(key, list.filter(id => id !== ARGV[0]));
            }
            Gio.Settings.sync();
        ' "$uuid" || echo 'Sign out and back in to refresh the GNOME top bar.'
    fi
    rm -- "$extension/extension.js" "$extension/metadata.json" "$extension/anyspeaker.png"
    rmdir --ignore-fail-on-non-empty -- "$extension"
elif [[ -e $extension ]]; then
    kept=true
fi
for size in 16 24 32 48 64 96 128 256 512; do
    remove_file "$icons/${size}x${size}/apps/anyspeaker.png"
done
remove_file "$apps/anyspeaker.desktop"
# Also handle direct removal of older installations with a separate launcher.
remove_file "$apps/anyspeaker-uninstall.desktop"
remove_file "$bin"
remove_file "$bin-firewall"
remove_file "$bin-uninstall"
rm -- "$receipt"
rmdir --ignore-fail-on-non-empty -- "$data/anyspeaker"

if [[ -d $icons ]]; then
    touch "$icons"
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache --force --ignore-theme-index --quiet "$icons" || echo "Icon cache refresh skipped"
    fi
fi
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$apps" || echo "Launcher cache refresh skipped"
fi
if [[ $kept == true ]]; then
    message 'Removed the original AnySpeaker files. Changed or unrecognised files were kept.'
else
    message 'AnySpeaker was uninstalled.'
fi
