#!/usr/bin/env bash
# Exercise the download and source installer without a real app, audio or session bus.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
export HOME="$temp/home with spaces" XDG_DATA_HOME="$temp/my data" XDG_STATE_HOME="$temp/my state"
export XDG_CONFIG_HOME="$temp/config" FAVORITES="$temp/favorites"
export TEST_DESKTOP="$HOME/Mon bureau"
shortcut="$TEST_DESKTOP/anyspeaker.desktop"
export DISPLAY=:99999 WAYLAND_DISPLAY= DBUS_SESSION_BUS_ADDRESS="unix:path=$temp/no-bus"
export GSETTINGS_BACKEND=memory XDG_CURRENT_DESKTOP=GNOME
export PATH="$temp/tools:$PATH" LOG="$temp/actions"
bundle="$temp/Extracted app"
apps="$XDG_DATA_HOME/applications"
old_launcher="$apps/anyspeaker-uninstall.desktop"
receipt="$XDG_DATA_HOME/anyspeaker/installed.sha256"
runtime="$XDG_DATA_HOME/anyspeaker/runtime"
extension="$XDG_DATA_HOME/gnome-shell/extensions/anyspeaker@anyspeaker.local"
icons="$XDG_DATA_HOME/icons/hicolor"
bin="$HOME/.local/bin/anyspeaker"
mkdir -p "$temp/tools" "$bundle/support/assets" "$XDG_STATE_HOME/iphone-live" "$apps"
mkdir -p "$XDG_CONFIG_HOME" "$TEST_DESKTOP"
echo '["before.desktop","after.desktop"]' > "$FAVORITES"
mkdir -p "$bundle"/runtime/{bin,lib,libexec,share/doc}
cp install.sh uninstall.sh "$bundle/"
cp packaging/linux/{firewall-linux,shortcuts}.sh "$bundle/support/"
# Start with the old launcher artwork to exercise an icon-only extension update.
cp assets/anyspeaker.png "$bundle/support/assets/anyspeaker-panel.png"
cp -r packaging/linux/gnome "$bundle/support/"
echo 'retain me' > "$XDG_STATE_HOME/iphone-live/report"
echo 'custom shortcut' > "$apps/iphone-live.desktop"
echo 'unrelated' > "$apps/other.desktop"
for tool in pactl update-desktop-database gtk-update-icon-cache; do
    ln -s /bin/true "$temp/tools/$tool"
done
cat > "$temp/tools/gst-inspect-1.0" <<'TOOL'
#!/bin/bash
[[ $1 != "${MISSING_PLUGIN:-}" ]]
TOOL
cat > "$temp/tools/gjs" <<'TOOL'
#!/usr/bin/env node
// Run the installer's actual Dash logic against an isolated settings store.
const fs = require("node:fs");
const [, , option, script, ...args] = process.argv;
if (option !== "-c") process.exit(1);
if (!script.includes("favorite-apps")) {
    fs.appendFileSync(process.env.LOG, "gjs\n");
    process.exit(0);
}
const favorites = process.env.FAVORITES;
class Settings {
    is_writable(key) { return key === "favorite-apps" && !process.env.LOCKED; }
    get_strv(key) {
        if (key !== "favorite-apps") throw Error(key);
        return JSON.parse(fs.readFileSync(favorites));
    }
    set_strv(key, values) {
        if (!this.is_writable(key)) return false;
        fs.writeFileSync(favorites, JSON.stringify(values) + "\n");
        return true;
    }
    static sync() {}
}
const imports = {gi: {Gio: {Settings}}, system: process};
new Function("imports", "ARGV", "print", script)(imports, args, console.log);
TOOL
cat > "$temp/tools/xdg-user-dir" <<'TOOL'
#!/bin/bash
[[ $1 == DESKTOP && -n ${TEST_DESKTOP:-} ]] || exit 1
printf '%s\n' "$TEST_DESKTOP"
TOOL
cat > "$temp/tools/zenity" <<'TOOL'
#!/bin/bash
echo "$1" >> "$LOG"
[[ $1 != --question || ${ANSWER:-} == yes ]]
TOOL
cat > "$bundle/runtime/libexec/anyspeaker" <<'TOOL'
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
set -eu
runtime="$(dirname -- "$0")/runtime"
if [[ $0 == "$HOME/.local/bin/anyspeaker" ]]; then
    runtime="${XDG_DATA_HOME:-$HOME/.local/share}/anyspeaker/runtime"
fi
[[ -x $runtime/bin/pactl && -x $runtime/bin/timeout ]]
exec "$runtime/libexec/anyspeaker" "$@"
TOOL
chmod +x "$temp/tools/"{gjs,zenity,gst-inspect-1.0,xdg-user-dir}
# Simulate an extractor that discards executable bits.
echo pactl > "$bundle/runtime/bin/pactl"
echo timeout > "$bundle/runtime/bin/timeout"
echo GTK > "$bundle/runtime/lib/gtk.so"
echo obsolete > "$bundle/runtime/lib/old.so"
echo notice > "$bundle/runtime/share/doc/Third-party notices.txt"
manifest() {
    (cd "$bundle" && find runtime -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum -- > support/runtime.sha256)
}
manifest
wait_for_start() {
    for _ in {1..100}; do
        if grep -q "^started $1$" "$LOG"; then return; fi
        sleep 0.025
    done
    echo "App failed to start" >&2
    exit 1
}

export MISSING_PLUGIN=opusenc
"$bundle/install.sh"
wait_for_start GTK
cmp "$bin" "$bundle/anyspeaker"
diff -r "$runtime" "$bundle/runtime"
sha256sum --quiet --check "$receipt"
cmp "$bin-uninstall" uninstall.sh
cmp "$bin-firewall" packaging/linux/firewall-linux.sh
"$bin-firewall" --help | grep -q -- --install
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
cmp "$extension/anyspeaker.png" assets/anyspeaker.png
grep -Fqx "Exec=\"$bin\"" "$apps/anyspeaker.desktop"
cmp "$shortcut" "$apps/anyspeaker.desktop"
[[ -x $shortcut ]]
grep -Fxq '["before.desktop","after.desktop","anyspeaker.desktop"]' "$FAVORITES"
[[ -x $bin-uninstall && ! -e $old_launcher && ! -L $old_launcher ]]
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$apps/anyspeaker.desktop"
fi
[[ -f $icons/16x16/apps/anyspeaker.png && -f $icons/512x512/apps/anyspeaker.png ]]
# The real process is the runtime executable, not the launcher script.
running="$runtime/libexec/anyspeaker"
mv "$running" "$temp/fake"
cp "$(command -v sleep)" "$running"
"$running" 10 &
pid=$!
for _ in {1..100}; do
    [[ /proc/$pid/exe -ef $running ]] && break
    sleep 0.025
done
[[ /proc/$pid/exe -ef $running ]]
if "$bundle/install.sh" --no-start > "$temp/busy" 2>&1; then exit 1; fi
grep -q 'Close AnySpeaker' "$temp/busy"
if "$bin-uninstall" --yes > "$temp/busy" 2>&1; then exit 1; fi
grep -q 'Close AnySpeaker' "$temp/busy"
kill "$pid"
wait "$pid" || true
mv "$temp/fake" "$running"
# A partial download, extra file, broken link or corrupt library must not
# replace the previous working installation.
reject_upgrade() {
    if "$bundle/install.sh" --no-start; then exit 1; fi
    sha256sum --quiet --check "$receipt"
}
mv "$bundle/runtime/lib/gtk.so" "$temp/saved"
reject_upgrade
ln -s "$temp/saved" "$bundle/runtime/lib/gtk.so"
reject_upgrade
unlink "$bundle/runtime/lib/gtk.so"
mv "$temp/saved" "$bundle/runtime/lib/gtk.so"
echo changed > "$bundle/runtime/lib/gtk.so"
reject_upgrade
unlink "$bundle/runtime/lib/old.so"
manifest
touch "$bundle/runtime/lib/extra.so"
reject_upgrade
unlink "$bundle/runtime/lib/extra.so"
# An upgrade retires only the old launcher recorded by the previous installer.
echo '# launcher update' >> "$bundle/anyspeaker"
printf '[Desktop Entry]\nExec="%s"\n' "$bin-uninstall" > "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
cp assets/anyspeaker-panel.png "$bundle/support/assets/"
"$bundle/install.sh" --no-start > "$temp/upgrade.log"
grep -Fq 'Sign out and back in once to load the updated AnySpeaker' "$temp/upgrade.log"
cmp "$extension/anyspeaker.png" assets/anyspeaker-panel.png
cmp "$XDG_DATA_HOME/anyspeaker/gnome/anyspeaker.png" assets/anyspeaker-panel.png
sha256sum --quiet --check "$extension/.anyspeaker.sha256"
diff -r "$runtime" "$bundle/runtime"
sha256sum --quiet --check "$receipt"
[[ ! -e $old_launcher && ! -L $old_launcher && -x $bin-uninstall ]]
if grep -Fq -- "$old_launcher" "$receipt"; then exit 1; fi
grep -Fxq -- "$(sha256sum -- "$bin-uninstall")" "$receipt"
cmp "$shortcut" "$apps/anyspeaker.desktop"
grep -Fxq '["before.desktop","after.desktop","anyspeaker.desktop"]' "$FAVORITES"
[[ $(grep -c '^started' "$LOG") == 1 && $(grep -c '^gjs$' "$LOG") == 1 ]]
"$bin-uninstall" </dev/null
[[ -x $bin ]]
grep -q '^--question$' "$LOG"

# The installed app and helper still work after the extracted folder has moved.
mv "$bundle" "$temp/moved"
"$bin"
[[ $(grep -c '^started GTK$' "$LOG") == 2 ]]
ANSWER=yes "$bin-uninstall" </dev/null
[[ ! -e $runtime && ! -e $bin && ! -e $bin-uninstall && ! -e $bin-firewall && ! -d $extension ]]
[[ ! -e $apps/anyspeaker.desktop && ! -e $apps/anyspeaker-uninstall.desktop ]]
[[ ! -e $shortcut ]]
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"
[[ ! -e $icons/16x16/apps/anyspeaker.png && ! -e $icons/512x512/apps/anyspeaker.png ]]
[[ $(grep -c '^gjs$' "$LOG") == 2 ]]
grep -q 'retain me' "$XDG_STATE_HOME/anyspeaker/report"
grep -q 'custom shortcut' "$apps/iphone-live.desktop"
grep -q 'unrelated' "$apps/other.desktop"

# Preserve changes to the installed app on removal.
bundle="$temp/moved"
"$bundle/install.sh" --no-start
cmp "$bin" "$bundle/anyspeaker"
[[ ! -e $old_launcher && ! -L $old_launcher && -x $bin-uninstall ]]
cmp "$bin-firewall" packaging/linux/firewall-linux.sh
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
cmp "$extension/anyspeaker.png" assets/anyspeaker-panel.png
[[ -e $icons/512x512/apps/anyspeaker.png ]]
# Users can remove shortcuts independently of the app. An upgrade must not
# recreate either one, or take ownership of a later manual pin.
unlink "$shortcut"
echo '["before.desktop","after.desktop"]' > "$FAVORITES"
# Preserve a customised file and never follow a symlink, even if its target
# has the same bytes as the old installer's launcher.
echo 'original' > "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
echo 'custom' >> "$old_launcher"
"$bundle/install.sh" --no-start
grep -qx 'custom' "$old_launcher"
[[ ! -e $shortcut ]]
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"
echo '["before.desktop","anyspeaker.desktop","after.desktop"]' > "$FAVORITES"
ln -sf "$apps/other.desktop" "$old_launcher"
sha256sum -- "$old_launcher" >> "$receipt"
"$bundle/install.sh" --no-start
[[ -L $old_launcher ]]
echo edited > "$runtime/lib/gtk.so"
if "$bundle/install.sh" --no-start; then exit 1; fi
grep -qx edited "$runtime/lib/gtk.so"
ln -s "$apps" "$runtime/lib/link"
sha256sum -- "$runtime/lib/link/other.desktop" >> "$receipt"
echo 'custom launcher' > "$apps/anyspeaker.desktop"
echo 'custom helper' > "$bin-firewall"
ln -sf "$apps/other.desktop" "$icons/512x512/apps/anyspeaker.png"
"$bundle/uninstall.sh" --yes
"$bundle/uninstall.sh" --yes
[[ ! -e $bin && ! -e $extension && -L $icons/512x512/apps/anyspeaker.png && -L $old_launcher ]]
[[ ! -e $runtime/libexec && ! -e $runtime/bin && -L $runtime/lib/link ]]
grep -qx edited "$runtime/lib/gtk.so"
mv "$runtime" "$temp/kept"
grep -Fxq '["before.desktop","anyspeaker.desktop","after.desktop"]' "$FAVORITES"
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
[[ ! -e $stage && $(grep -c '^started GTK$' "$LOG") == 3 ]]
cmp "$bin" "$bundle/anyspeaker"
diff -r "$runtime" "$bundle/runtime"
stage=$(mktemp -d "$temp/anyspeaker-update-XXXXXX")
if bash -c "$maintenance" anyspeaker install "$stage" "$package"; then exit 1; fi
[[ ! -e $stage && -x $bin ]]
grep -q '^--error$' "$LOG"
echo 'modified' >> "$bin-uninstall"
if bash -c "$maintenance" anyspeaker uninstall; then exit 1; fi
[[ -x $bin ]]
"$bundle/install.sh" --no-start
bash -c "$maintenance" anyspeaker uninstall
[[ ! -e $runtime && ! -e $bin && ! -e $bin-uninstall && ! -e $extension ]]
grep -q 'retain me' "$XDG_STATE_HOME/anyspeaker/report"
grep -q 'unrelated' "$apps/other.desktop"

# Opt-outs stay in effect across automatic updates. The installed Settings
# action can add both later, even without the original download.
grep -Fxq '["before.desktop","anyspeaker.desktop","after.desktop"]' "$FAVORITES"
echo '["before.desktop","after.desktop"]' > "$FAVORITES"
"$bundle/install.sh" --no-dash --no-start --no-desktop
"$bundle/install.sh" --no-start
[[ ! -e $shortcut ]]
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"
bash "$XDG_DATA_HOME/anyspeaker/shortcuts.sh" install
cmp "$shortcut" "$apps/anyspeaker.desktop"
grep -Fxq '["before.desktop","after.desktop","anyspeaker.desktop"]' "$FAVORITES"
echo '# My edits' >> "$shortcut"
"$bundle/install.sh" --desktop --dash --no-start
grep -Fxq '# My edits' "$shortcut"
"$bin-uninstall" --yes
grep -Fxq '# My edits' "$shortcut"
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"
unlink "$shortcut"

# A locked Dash and a pre-existing symlink are never replaced or removed.
ln -s "$apps/other.desktop" "$shortcut"
LOCKED=1 "$bundle/install.sh" --no-start
[[ -L $shortcut ]]
"$bin-uninstall" --yes
[[ -L $shortcut ]]
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"
grep -Fxq unrelated "$apps/other.desktop"
unlink "$shortcut"

# A disabled desktop maps to HOME. The existing default folder must be
# ignored, even when it is writable.
mkdir -p "$HOME/Desktop"
TEST_DESKTOP="$HOME/" "$bundle/install.sh" --no-start --no-dash
[[ ! -e $HOME/anyspeaker.desktop && ! -e $HOME/Desktop/anyspeaker.desktop ]]
"$bin-uninstall" --yes

# Each format has its own launcher and pin, but shares one Shell extension.
source packaging/linux/shortcuts.sh
foreign="$apps/io.github.hend013.AnySpeaker.desktop"
foreign_dir="$XDG_DATA_HOME/anyspeaker-flatpak"
"$bundle/install.sh" --no-start
cp "$apps/anyspeaker.desktop" "$foreign"
install_shortcuts "$foreign" "$foreign_dir" packaging/linux/gnome assets/anyspeaker-panel.png yes yes
[[ -x $TEST_DESKTOP/io.github.hend013.AnySpeaker.desktop ]]
"$bin-uninstall" --yes
[[ -f $extension/extension.js && ! -e $shortcut ]]
grep -Fxq '["before.desktop","after.desktop","io.github.hend013.AnySpeaker.desktop"]' "$FAVORITES"
unlink "$foreign"
uninstall_shortcuts "$foreign" "$foreign_dir"
[[ ! -e $extension && ! -e $TEST_DESKTOP/io.github.hend013.AnySpeaker.desktop ]]
grep -Fxq '["before.desktop","after.desktop"]' "$FAVORITES"

# A source-tree installation still targets GTK and does not open the app.
export HOME="$temp/source user" XDG_CURRENT_DESKTOP=KDE
unset XDG_DATA_HOME XDG_STATE_HOME DISPLAY MISSING_PLUGIN TEST_DESKTOP
mkdir -p "$HOME/Bureau avec espaces"
cat > "$XDG_CONFIG_HOME/user-dirs.dirs" <<'DIRS'
XDG_DESKTOP_DIR="$HOME/Bureau avec espaces"
touch "$HOME/never-source-user-dirs"
DIRS
shortcut="$HOME/Bureau avec espaces/anyspeaker.desktop"
"$bundle/install.sh" --no-start
[[ -x $HOME/.local/share/anyspeaker/runtime/libexec/anyspeaker ]]
[[ -x $shortcut && ! -e $HOME/never-source-user-dirs ]]
mv "$bundle/support" "$bundle/source"
mkdir -p "$bundle/target/release" "$bundle/packaging/linux"
install -m755 "$bundle/runtime/libexec/anyspeaker" "$bundle/target/release/anyspeaker"
mv "$bundle/source/gnome" "$bundle/packaging/linux/"
mv "$bundle/source/firewall-linux.sh" "$bundle/packaging/linux/"
mv "$bundle/source/shortcuts.sh" "$bundle/packaging/linux/"
mv "$bundle/source/assets" "$bundle/"
"$bundle/install.sh"
cmp "$HOME/.local/bin/anyspeaker" "$bundle/target/release/anyspeaker"
[[ ! -e $HOME/.local/share/anyspeaker/runtime ]]
[[ ! -e $HOME/.local/share/applications/anyspeaker-uninstall.desktop ]]
cmp "$HOME/.local/bin/anyspeaker-firewall" packaging/linux/firewall-linux.sh
extension="$HOME/.local/share/gnome-shell/extensions/anyspeaker@anyspeaker.local"
[[ ! -e $extension ]]
XDG_CURRENT_DESKTOP=GNOME "$bundle/install.sh"
cmp "$extension/extension.js" packaging/linux/gnome/extension.js
cmp "$extension/metadata.json" packaging/linux/gnome/metadata.json
cmp "$extension/anyspeaker.png" assets/anyspeaker-panel.png
[[ $(grep -c '^started' "$LOG") == 3 ]]
printf 'n\n' | "$bundle/uninstall.sh"
[[ -x $HOME/.local/bin/anyspeaker ]]
printf 'yes\n' | "$bundle/uninstall.sh"
[[ ! -e $HOME/.local/bin/anyspeaker && ! -e $HOME/.local/share/applications/anyspeaker.desktop ]]
[[ ! -e $HOME/.local/bin/anyspeaker-firewall ]]
[[ ! -e $extension && ! -e $shortcut && ! -e $HOME/never-source-user-dirs ]]

# Without xdg-user-dir or a configuration, use an existing Desktop only.
unlink "$XDG_CONFIG_HOME/user-dirs.dirs"
"$bundle/install.sh"
[[ ! -e $HOME/Desktop ]]
"$bundle/uninstall.sh" --yes
mkdir "$HOME/Desktop"
"$bundle/install.sh"
[[ -x $HOME/Desktop/anyspeaker.desktop ]]
"$bundle/uninstall.sh" --yes
[[ ! -e $HOME/Desktop/anyspeaker.desktop ]]
echo 'Linux installer, runtime, start, upgrades, desktop and GNOME shortcuts and uninstall passed.'
