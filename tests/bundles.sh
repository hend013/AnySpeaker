#!/usr/bin/env bash
# Exercise actual release downloads without touching the user's installation.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
name=AnySpeaker-$version-linux-x64
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
export HOME="$temp/test user" XDG_DATA_HOME="$temp/user data" XDG_CACHE_HOME="$temp/cache"
export XDG_CONFIG_HOME="$temp/config" XDG_STATE_HOME="$temp/state" XDG_CURRENT_DESKTOP=KDE
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
mkdir -p "$HOME/Desktop" "$XDG_CONFIG_HOME"
echo 'XDG_DESKTOP_DIR="$HOME/Desktop"' > "$XDG_CONFIG_HOME/user-dirs.dirs"
bin="$HOME/.local/bin/anyspeaker"
unzip -q "dist/$name.zip" -d "$temp"
# The launcher and installer must keep working after the extracted copy moves.
bash "$temp/$name/install.sh" --no-start
cmp "$HOME/Desktop/anyspeaker.desktop" "$XDG_DATA_HOME/applications/anyspeaker.desktop"
unlink "$HOME/Desktop/anyspeaker.desktop"
mv "$temp/$name" "$temp/extracted ZIP"
PATH=/nonexistent "$bin" --check-runtime
sha256sum --quiet -c "$XDG_DATA_HOME/anyspeaker/installed.sha256"
# Exercise the same upgrade path and bundled tools used by the updater.
runtime="$XDG_DATA_HOME/anyspeaker/runtime"
PATH="$runtime/bin" LD_LIBRARY_PATH="$runtime/lib" "$runtime/bin/tar" -xzf "dist/$name.tar.gz" -C "$temp"
diff -qr "$temp/extracted ZIP" "$temp/$name"
bash "$temp/$name/install.sh" --no-start
[[ ! -e $HOME/Desktop/anyspeaker.desktop ]]
"$bin" --install-shortcuts
[[ -x $HOME/Desktop/anyspeaker.desktop ]]
PATH=/nonexistent "$bin" --check-runtime
"$bin-uninstall" --yes
[[ ! -e $bin && ! -e $runtime && ! -e $HOME/Desktop/anyspeaker.desktop ]]
"dist/$name.AppImage" --appimage-extract-and-run --check-runtime

# Integrate the actual portable packages side by side in this temporary account.
# An AppImage mount disappears at exit. The registered path must remain usable.
id=io.github.hend013.AnySpeaker
image="$HOME/Any Speaker 100%.AppImage"
launcher="$XDG_DATA_HOME/applications/$id.AppImage.desktop"
icon="$XDG_DATA_HOME/icons/hicolor/256x256/apps/$id.AppImage.png"
cp "dist/$name.AppImage" "$image"
"$image" --appimage-extract-and-run --install-shortcuts
grep -Fq "Exec=\"$HOME/Any Speaker 100%%.AppImage\"" "$launcher"
desktop-file-validate "$launcher"
cmp "$HOME/Desktop/$id.AppImage.desktop" "$launcher"
[[ -s $icon ]]
image="$HOME/New location.AppImage"
mv "$HOME/Any Speaker 100%.AppImage" "$image"
"$image" --appimage-extract-and-run --install-shortcuts
grep -Fq "Exec=\"$image\"" "$HOME/Desktop/$id.AppImage.desktop"

export XDG_RUNTIME_DIR="$temp/runtime" FLATPAK_USER_DIR="$temp/flatpak"
mkdir -m700 "$XDG_RUNTIME_DIR"
flatpak install --user --noninteractive --bundle --no-deps --no-related "dist/$name.flatpak"
deployment=$(flatpak info --user --show-location "$id")
helper="$deployment/files/share/anyspeaker/integrate.sh"
bash "$helper" install
cmp "$HOME/Desktop/$id.desktop" "$deployment/export/share/applications/$id.desktop"
desktop-file-validate "$HOME/Desktop/$id.desktop"
"$image" --appimage-extract-and-run --remove-shortcuts
[[ ! -e $launcher && ! -e $icon && ! -e $HOME/Desktop/$id.AppImage.desktop ]]
[[ -x $HOME/Desktop/$id.desktop ]]
bash "$helper" remove
[[ ! -e $HOME/Desktop/$id.desktop && -f $deployment/export/share/applications/$id.desktop ]]
echo 'ZIP, AppImage and Flatpak menu entries and desktop shortcuts passed.'
