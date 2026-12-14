#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
for tool in ip qrencode pactl timeout gst-inspect-1.0; do
    command -v "$tool" >/dev/null || { echo "Missing $tool"; exit 1; }
done
for plugin in pipewiresrc pulsesrc appsink spectrum volume equalizer-10bands opusenc rtpopuspay adpcmenc flacenc webrtcbin nicesrc nicesink; do
    gst-inspect-1.0 "$plugin" >/dev/null || { echo "Missing GStreamer plugin $plugin"; exit 1; }
done
data="${XDG_DATA_HOME:-$HOME/.local/share}"
state="${XDG_STATE_HOME:-$HOME/.local/state}"
bin="$HOME/.local/bin/anyspeaker"
apps="$data/applications"
icons="$data/icons/hicolor"
launcher="$apps/anyspeaker.desktop"
mkdir -p "$apps" "$(dirname "$bin")"

desktop_entry() {
    cat <<EOF
[Desktop Entry]
Type=Application
Name=$1
Exec="$HOME/.local/bin/$2"
Icon=$icons/512x512/apps/$2.png
StartupWMClass=$2
Terminal=false
Categories=AudioVideo;Audio;
Keywords=Rust;Audio;Phone;Stream;
EOF
}

target/release/anyspeaker --install-icons "$icons"
install -m755 target/release/anyspeaker "$bin.new"
mv -T -- "$bin.new" "$bin"
entry=$(mktemp "$apps/.anyspeaker.XXXXXX")
trap 'rm -f -- "$entry"' EXIT
desktop_entry AnySpeaker anyspeaker > "$entry"
chmod 644 "$entry"
mv -T -- "$entry" "$launcher"
trap - EXIT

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
if [[ ":${XDG_CURRENT_DESKTOP:-}:" == *:GNOME:* ]]; then
    uuid=anyspeaker@anyspeaker.local
    extension="$data/gnome-shell/extensions/$uuid"
    first_install=false
    [[ -e "$extension/metadata.json" ]] || first_install=true
    install -Dm644 -t "$extension" gnome/extension.js gnome/metadata.json assets/anyspeaker.png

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
    fi
fi
echo 'Installed. Press Super and search for AnySpeaker.'
