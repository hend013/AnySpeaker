#!/usr/bin/env bash
# Shared by the archive, AppImage and Flatpak host installers. No sandbox needs
# access to the desktop, GNOME settings or the host's extension directory.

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

# Never source user-dirs.dirs. Only expand its standard literal $HOME prefix.
_shortcut_desktop() {
    local dir= config="${XDG_CONFIG_HOME:-$HOME/.config}/user-dirs.dirs"
    if command -v xdg-user-dir >/dev/null; then
        dir=$(xdg-user-dir DESKTOP 2>/dev/null) || dir=
    fi
    if [[ -z $dir ]]; then
        dir="$HOME/Desktop"
        if [[ -f $config ]] && grep -Eq '^[[:space:]]*XDG_DESKTOP_DIR[[:space:]]*=' "$config"; then
            dir=$(sed -n 's/^[[:space:]]*XDG_DESKTOP_DIR[[:space:]]*=[[:space:]]*"\(.*\)"[[:space:]]*$/\1/p' "$config")
            if [[ $dir == '$HOME/'* ]]; then
                dir="$HOME/${dir#*/}"
            fi
        fi
    fi
    [[ $dir == /* && $dir != *$'\n'* && -d $dir && ! -L $dir && ! $dir -ef $HOME ]] || return 1
    printf '%s\n' "${dir%/}"
}

_shortcut_owned() {
    [[ -f $1 && ! -L $1 && -f $2 && ! -L $2 ]] &&
        grep -Fxq -- "$(sha256sum -- "$1")" "$2"
}

matches_sha() {
    [[ -f $1 && ! -L $1 ]] && [[ "$(sha256sum < "$1")" == "$2  -" ]]
}

# Work with the typed array so names, ordering and unrelated favorites survive.
_shortcut_dash() {
    command -v gjs >/dev/null || return 1
    gjs -c '
        const {Gio} = imports.gi;
        const [action, id] = ARGV;
        const prefs = new Gio.Settings({schema_id: "org.gnome.shell"});
        const key = "favorite-apps";
        const list = prefs.get_strv(key);
        const present = list.includes(id);
        if ((action === "add" && !present) || (action === "remove" && present)) {
            if (!prefs.is_writable(key) ||
                !prefs.set_strv(key, present ? list.filter(item => item !== id) : [...list, id]))
                imports.system.exit(1);
            Gio.Settings.sync();
            print(present ? "removed" : "added");
        } else {
            print(present ? "present" : "absent");
        }
    ' "$1" "$2"
}

_shortcut_extension_owned() {
    local file
    [[ ! -L $extension ]] || return 1
    for file in extension.js metadata.json anyspeaker.png; do
        _shortcut_owned "$extension/$file" "$1" || return 1
    done
}

_shortcut_install_extension() {
    local gnome=$1 png=$2 old_uuid previous first_install=false updated=false file
    local hashes="$extension/.anyspeaker.sha256" old=iphone-live
    [[ ! -L $extension ]] || return 1
    for file in "$extension/"{extension.js,metadata.json,anyspeaker.png} "$hashes"; do
        [[ ! -L $file && ( ! -e $file || -f $file ) ]] || return 1
    done
    if [[ -e $extension/metadata.json || -e $extension/extension.js || -e $extension/anyspeaker.png || -e $hashes ]]; then
        # Older ZIP installations recorded these files in the app receipt.
        _shortcut_extension_owned "$hashes" ||
            _shortcut_extension_owned "$data/anyspeaker/installed.sha256" || return 1
    else
        first_install=true
    fi
    cmp -s "$gnome/extension.js" "$extension/extension.js" || updated=true
    cmp -s "$png" "$extension/anyspeaker.png" || updated=true
    mkdir -p "$extension" &&
        install -m 644 "$gnome/extension.js" "$gnome/metadata.json" "$extension/" &&
        install -m 644 "$png" "$extension/anyspeaker.png" &&
        sha256sum -- "$extension/"{extension.js,metadata.json,anyspeaker.png} > "$hashes" || return 1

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
    # on upgrades, including a previously disabled extension.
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
            echo 'Sign out and back in once to load the AnySpeaker top bar button and Quick Settings shortcut.'
        else
            echo 'After signing back in, enable AnySpeaker in GNOME Extensions for the top bar button and Quick Settings shortcut.'
        fi
    elif [[ "$updated" == true ]]; then
        echo 'Sign out and back in once to load the updated AnySpeaker top bar button and Quick Settings shortcut.'
    fi
}

_shortcut_remove_extension() {
    local other hashes="$extension/.anyspeaker.sha256"
    # The three launchers use the same Shell extension. Leave it in place
    # until the last installer that registered it is removed.
    for other in "$data"/anyspeaker{,-appimage,-flatpak}; do
        [[ $other != "$state_dir" && -f $other/shortcuts.sha256 ]] || continue
        if grep -Fxq '# extension' "$other/shortcuts.sha256"; then
            return 0
        fi
    done
    _shortcut_extension_owned "$hashes" || return 0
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
    rm -- "$hashes" "$extension/extension.js" "$extension/metadata.json" "$extension/anyspeaker.png"
    rmdir --ignore-fail-on-non-empty -- "$extension"
}

_shortcut_recorded() {
    [[ -f $record && ! -L $record ]] && grep -Fxq "# $1" "$record"
}

_shortcut_copy() {
    local dir file temp
    if ! dir=$(_shortcut_desktop); then
        if [[ $desktop == yes ]]; then
            echo 'No desktop folder is enabled. Open AnySpeaker from the applications menu.'
        fi
        return 0
    fi
    file="$dir/$id"
    if _shortcut_owned "$file" "$record"; then
        # Preserve trust metadata on unchanged copies.
        if [[ $desktop == no ]] || cmp -s "$launcher" "$file"; then
            sha256sum -- "$file" >> "$next"
            return 0
        fi
    elif [[ -e $file || -L $file ]]; then
        echo "Kept existing desktop shortcut $file."
        return 0
    elif [[ $desktop == no || ( $desktop == auto && -e $record ) ]]; then
        return 0
    fi
    temp=$(mktemp "$dir/.anyspeaker.XXXXXX") || return 1
    if install -m755 "$launcher" "$temp" && mv -T -- "$temp" "$file"; then
        sha256sum -- "$file" >> "$next"
        echo 'Added a desktop shortcut. Your desktop may ask you to allow launching it.'
    else
        rm -f -- "$temp"
        return 1
    fi
}

_shortcut_pin() {
    local action=check managed=false result
    if _shortcut_recorded dash; then
        managed=true
    fi
    if [[ $dash == yes ]] || { [[ $dash == auto ]] && ! _shortcut_recorded 'dash checked'; }; then
        action=add
    fi
    echo '# dash checked' >> "$next"
    if [[ $action == check && $managed == false ]]; then
        return 0
    fi
    if result=$(_shortcut_dash "$action" "$id"); then
        if [[ $result == added ]]; then
            echo 'Added AnySpeaker to the GNOME Dash.'
            managed=true
        elif [[ $result == absent ]]; then
            # A removed pin must never be restored or claimed on upgrade.
            managed=false
        fi
    elif [[ $action == add ]]; then
        echo 'To pin AnySpeaker to the GNOME Dash, right-click it in Applications and choose Pin to Dash.'
    fi
    if [[ $managed == true ]]; then
        echo '# dash' >> "$next"
    fi
}

# install_shortcuts launcher state_dir gnome_dir icon_png [desktop] [dash]
# auto adds once, yes also repairs a removed shortcut, no skips adding it.
install_shortcuts() (
    local launcher=$1 state_dir=$2 desktop=${5:-auto} dash=${6:-auto}
    local data="${XDG_DATA_HOME:-$HOME/.local/share}" uuid=anyspeaker@anyspeaker.local
    local id=${launcher##*/} record="$state_dir/shortcuts.sha256" extension="$data/gnome-shell/extensions/$uuid" next
    [[ -f $launcher && $state_dir == /* && ! -L $state_dir ]] || return 1
    if [[ -L $record ]] || { [[ -e $record ]] && ! _shortcut_recorded "$id"; }; then
        echo "Kept unrecognised shortcuts record $record."
        return 0
    fi
    mkdir -p "$state_dir"
    next=$(mktemp "$state_dir/.shortcuts.XXXXXX")
    trap 'rm -f -- "$next"' EXIT
    echo "# $id" > "$next"
    _shortcut_copy || echo 'Could not write the desktop shortcut. Use the applications menu instead.'
    if [[ ":${XDG_CURRENT_DESKTOP:-}:" == *:GNOME:* ]]; then
        _shortcut_pin
        if _shortcut_install_extension "$3" "$4"; then
            echo '# extension' >> "$next"
        else
            echo 'Could not update the GNOME extension. Check AnySpeaker in GNOME Extensions.'
        fi
    else
        if [[ -f $record ]]; then
            grep -Ex '# (extension|dash)' "$record" >> "$next" || true
        fi
        if [[ $dash == no ]] || _shortcut_recorded 'dash checked'; then
            echo '# dash checked' >> "$next"
        fi
    fi
    mv -T -- "$next" "$record"
)

# Recompute every removal target from a known launcher ID and current XDG
# paths. A moved desktop or a changed shortcut must never cause other deletions.
uninstall_shortcuts() (
    local id=${1##*/} state_dir=$2 dir
    local data="${XDG_DATA_HOME:-$HOME/.local/share}" uuid=anyspeaker@anyspeaker.local
    local record="$state_dir/shortcuts.sha256" extension="$data/gnome-shell/extensions/$uuid"
    [[ $state_dir == /* && ! -L $state_dir ]] && _shortcut_recorded "$id" || return 0
    if dir=$(_shortcut_desktop) && _shortcut_owned "$dir/$id" "$record"; then
        rm -- "$dir/$id"
    fi
    if _shortcut_recorded dash; then
        _shortcut_dash remove "$id" >/dev/null || echo 'Remove the AnySpeaker pin from the GNOME Dash manually.'
    fi
    if _shortcut_recorded extension; then
        _shortcut_remove_extension
    fi
    rm -- "$record"
)

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    set -euo pipefail
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    state_dir="$data/anyspeaker"
    launcher="$data/applications/anyspeaker.desktop"
    gnome="$state_dir/gnome"
    if [[ $* != install || $0 != "$state_dir/shortcuts.sh" || -L $state_dir || -L $gnome || $EUID == 0 ]]; then
        echo 'Use the installed AnySpeaker Settings menu to add shortcuts.' >&2
        exit 1
    fi
    for file in "$0" "$launcher" "$gnome/"{extension.js,metadata.json,anyspeaker.png}; do
        if ! _shortcut_owned "$file" "$state_dir/installed.sha256"; then
            echo 'Missing or changed shortcut files. Run bash install.sh to restore them.' >&2
            exit 1
        fi
    done
    install_shortcuts "$launcher" "$state_dir" "$gnome" "$gnome/anyspeaker.png" yes yes
    echo 'AnySpeaker is available in the applications menu.'
fi
