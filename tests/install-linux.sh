#!/usr/bin/env bash
# Exercise the download and source installer without a real app, audio or session bus.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
export HOME="$temp/home with spaces" XDG_DATA_HOME="$temp/my data" XDG_STATE_HOME="$temp/my state"
export DISPLAY=:99999 WAYLAND_DISPLAY= DBUS_SESSION_BUS_ADDRESS="unix:path=$temp/no-bus"
export GSETTINGS_BACKEND=memory XDG_CURRENT_DESKTOP=GNOME
export PATH="$temp/tools:$PATH" LOG="$temp/actions"
bundle="$temp/Extracted app"
apps="$XDG_DATA_HOME/applications"
old_launcher="$apps/anyspeaker-uninstall.desktop"
receipt="$XDG_DATA_HOME/anyspeaker/installed.sha256"
extension="$XDG_DATA_HOME/gnome-shell/extensions/anyspeaker@anyspeaker.local"
icons="$XDG_DATA_HOME/icons/hicolor"
bin="$HOME/.local/bin/anyspeaker"
mkdir -p "$temp/tools" "$bundle/support/assets" "$XDG_STATE_HOME/iphone-live" "$apps"
cp install.sh uninstall.sh "$bundle/"
cp packaging/linux/firewall-linux.sh "$bundle/support/"
cp assets/anyspeaker.png "$bundle/support/assets/"
cp -r packaging/linux/gnome "$bundle/support/"
echo 'retain me' > "$XDG_STATE_HOME/iphone-live/report"
echo 'custom shortcut' > "$apps/iphone-live.desktop"
echo 'unrelated' > "$apps/other.desktop"
for tool in ip pactl parec qrencode update-desktop-database gtk-update-icon-cache; do
    ln -s /bin/true "$temp/tools/$tool"
done
cat > "$temp/tools/gst-inspect-1.0" <<'TOOL'
#!/bin/bash
[[ $1 != "${MISSING_PLUGIN:-}" ]]
TOOL
cat > "$temp/tools/gjs" <<'TOOL'
#!/bin/bash
echo "gjs" >> "$LOG"
TOOL
cat > "$temp/tools/zenity" <<'TOOL'
#!/bin/bash
echo "$1" >> "$LOG"
[[ $1 != --question || ${ANSWER:-} == yes ]]
TOOL
cat > "$bundle/support/anyspeaker-gtk" <<'TOOL'
#!/bin/bash
set -eu
if [[ ${1:-} == --install-icons ]]; then
    for size in 16 24 32 48 64 96 128 256 512; do
        dir="$2/${size}x${size}/apps"
        mkdir -p "$dir"
        echo "icon $size" > "$dir/anyspeaker.png"
    done
else
    echo "started GTK" >> "$LOG"
fi
TOOL
cat > "$bundle/anyspeaker" <<'TOOL'
#!/bin/bash
echo "started portable" >> "$LOG"
TOOL
chmod +x "$temp/tools/"{gjs,zenity,gst-inspect-1.0} "$bundle/support/anyspeaker-gtk" "$bundle/anyspeaker"
wait_for_start() {
    for _ in {1..100}; do
        if grep -q "^started $1$" "$LOG"; then return; fi
        sleep 0.025
    done
    echo "App failed to start" >&2
    exit 1
}

"$bundle/install.sh"
wait_for_start GTK
cmp "$bin" "$bundle/support/anyspeaker-gtk"
cmp "$bin-uninstall" uninstall.sh
cmp "$bin-firewall" packaging/linux/firewall-linux.sh
"$bin-firewall" --help | grep -q -- --install
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
grep -Fqx "Exec=\"$bin\"" "$apps/anyspeaker.desktop"
[[ -x $bin-uninstall && ! -e $old_launcher && ! -L $old_launcher ]]
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$apps/anyspeaker.desktop"
fi
[[ -f $icons/16x16/apps/anyspeaker.png && -f $icons/512x512/apps/anyspeaker.png ]]
# An upgrade retires only the old launcher recorded by the previous installer.
printf '[Desktop Entry]\nExec="%s"\n' "$bin-uninstall" > "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
"$bundle/install.sh" --no-start
[[ ! -e $old_launcher && ! -L $old_launcher && -x $bin-uninstall ]]
if grep -Fq -- "$old_launcher" "$receipt"; then exit 1; fi
grep -Fxq -- "$(sha256sum -- "$bin-uninstall")" "$receipt"
[[ $(grep -c '^started' "$LOG") == 1 && $(grep -c '^gjs$' "$LOG") == 1 ]]
"$bin-uninstall" </dev/null
[[ -x $bin ]]
grep -q '^--question$' "$LOG"

# The installed helper still works after the extracted folder has moved.
mv "$bundle" "$temp/moved"
ANSWER=yes "$bin-uninstall" </dev/null
[[ ! -e $bin && ! -e $bin-uninstall && ! -e $bin-firewall && ! -d $extension ]]
[[ ! -e $apps/anyspeaker.desktop && ! -e $apps/anyspeaker-uninstall.desktop ]]
[[ ! -e $icons/16x16/apps/anyspeaker.png && ! -e $icons/512x512/apps/anyspeaker.png ]]
[[ $(grep -c '^gjs$' "$LOG") == 2 ]]
grep -q 'retain me' "$XDG_STATE_HOME/anyspeaker/report"
grep -q 'custom shortcut' "$apps/iphone-live.desktop"
grep -q 'unrelated' "$apps/other.desktop"

# Portable installs use the same GNOME button, launcher and uninstaller.
bundle="$temp/moved"
MISSING_PLUGIN=webrtcbin "$bundle/install.sh"
wait_for_start portable
cmp "$bin" "$bundle/anyspeaker"
[[ ! -e $old_launcher && ! -L $old_launcher && -x $bin-uninstall ]]
cmp "$bin-firewall" packaging/linux/firewall-linux.sh
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
cmp "$extension/anyspeaker.png" assets/anyspeaker.png
[[ -e $icons/512x512/apps/anyspeaker.png ]]
# Preserve a customised file and never follow a symlink, even if its target
# has the same bytes as the old installer's launcher.
echo 'original' > "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
echo 'custom' >> "$old_launcher"
MISSING_PLUGIN=webrtcbin "$bundle/install.sh" --no-start
grep -qx 'custom' "$old_launcher"
ln -sf "$apps/other.desktop" "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
MISSING_PLUGIN=webrtcbin "$bundle/install.sh" --no-start
[[ -L $old_launcher ]]
echo 'custom launcher' > "$apps/anyspeaker.desktop"
echo 'custom helper' > "$bin-firewall"
ln -sf "$apps/other.desktop" "$icons/512x512/apps/anyspeaker.png"
"$bundle/uninstall.sh" --yes
"$bundle/uninstall.sh" --yes
[[ ! -e $bin && ! -e $extension && -L $icons/512x512/apps/anyspeaker.png && -L $old_launcher ]]
unlink "$old_launcher"
grep -q 'custom helper' "$bin-firewall"
grep -q 'custom launcher' "$apps/anyspeaker.desktop"
grep -q 'unrelated' "$apps/other.desktop"

# The GTK wizard hands over only after the process has released its binary.
# Exercise a restart, a broken update and a confirmed uninstall in this home.
maintenance=$(cat src/maintenance.sh)
package=AnySpeaker-10.0.0-linux-x64
stage=$(mktemp -d "$temp/anyspeaker-update-XXXXXX")
cp -r "$bundle" "$stage/$package"
bash -c "$maintenance" anyspeaker install "$stage" "$package"
[[ ! -e $stage && $(grep -c '^started GTK$' "$LOG") == 2 ]]
cmp "$bin" "$bundle/support/anyspeaker-gtk"
stage=$(mktemp -d "$temp/anyspeaker-update-XXXXXX")
if bash -c "$maintenance" anyspeaker install "$stage" "$package"; then exit 1; fi
[[ ! -e $stage && -x $bin ]]
grep -q '^--error$' "$LOG"
echo 'modified' >> "$bin-uninstall"
if bash -c "$maintenance" anyspeaker uninstall; then exit 1; fi
[[ -x $bin ]]
"$bundle/install.sh" --no-start
bash -c "$maintenance" anyspeaker uninstall
[[ ! -e $bin && ! -e $bin-uninstall && ! -e $extension ]]
grep -q 'retain me' "$XDG_STATE_HOME/anyspeaker/report"
grep -q 'unrelated' "$apps/other.desktop"

# A source-tree installation still targets GTK and does not open the app.
export HOME="$temp/source user" XDG_CURRENT_DESKTOP=KDE
unset XDG_DATA_HOME XDG_STATE_HOME DISPLAY
mv "$bundle/support" "$bundle/source"
mkdir -p "$bundle/target/release" "$bundle/packaging/linux"
mv "$bundle/source/anyspeaker-gtk" "$bundle/target/release/anyspeaker"
mv "$bundle/source/gnome" "$bundle/packaging/linux/"
mv "$bundle/source/firewall-linux.sh" "$bundle/packaging/linux/"
mv "$bundle/source/assets" "$bundle/"
"$bundle/install.sh"
cmp "$HOME/.local/bin/anyspeaker" "$bundle/target/release/anyspeaker"
[[ ! -e $HOME/.local/share/applications/anyspeaker-uninstall.desktop ]]
cmp "$HOME/.local/bin/anyspeaker-firewall" packaging/linux/firewall-linux.sh
extension="$HOME/.local/share/gnome-shell/extensions/anyspeaker@anyspeaker.local"
[[ ! -e $extension ]]
XDG_CURRENT_DESKTOP=GNOME "$bundle/install.sh"
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
cmp "$extension/metadata.json" packaging/linux/gnome/metadata.json
cmp "$extension/anyspeaker.png" assets/anyspeaker.png
[[ $(grep -c '^started' "$LOG") == 3 ]]
printf 'n\n' | "$bundle/uninstall.sh"
[[ -x $HOME/.local/bin/anyspeaker ]]
printf 'yes\n' | "$bundle/uninstall.sh"
[[ ! -e $HOME/.local/bin/anyspeaker && ! -e $HOME/.local/share/applications/anyspeaker.desktop ]]
[[ ! -e $HOME/.local/bin/anyspeaker-firewall ]]
[[ ! -e $extension ]]
echo 'Linux installer, automatic start, upgrades, fallback and uninstall passed.'
