# Embedded in the GTK app. The user has confirmed the action and the app has
# exited. Keep installer output available for errors after the GTK window closes.
set -eu
[[ $0 == anyspeaker ]] || { echo 'Use the AnySpeaker settings menu.' >&2; exit 1; }
bin="$HOME/.local/bin/anyspeaker"
notify() {
    if command -v zenity >/dev/null; then
        zenity "--$1" --no-markup --title AnySpeaker --text "$2" && return
    elif command -v kdialog >/dev/null; then
        local kind=msgbox
        [[ $1 != error ]] || kind=error
        kdialog --title AnySpeaker "--$kind" "$2" && return
    fi
    printf '%s\n' "$2" >&2
}
if [[ $1 == uninstall ]]; then
    receipt="${XDG_DATA_HOME:-$HOME/.local/share}/anyspeaker/installed.sha256"
    if [[ ! -f $bin-uninstall || -L $bin-uninstall ]] ||
       ! grep -Fxq -- "$(sha256sum -- "$bin-uninstall")" "$receipt"; then
        message='The uninstaller is missing or changed. Run install.sh again to restore it.'
    elif message=$(bash "$bin-uninstall" --yes 2>&1); then
        notify info "$message"
        exit
    fi
elif [[ $1 == install && $2 == /*/anyspeaker-update-?????? && $3 == AnySpeaker-*-linux-x64 ]]; then
    stage=$2
    cleanup() { rm -rf -- "$stage"; }
    trap cleanup EXIT
    if message=$(bash "$stage/$3/install.sh" --no-start 2>&1); then
        cleanup
        trap - EXIT
        exec "$bin"
    fi
fi
notify error "${message:-Could not finish the requested change.}"
exit 1
