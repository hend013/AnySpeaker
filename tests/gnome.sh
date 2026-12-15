#!/usr/bin/env bash
# Optional GNOME Shell test. Keep the compositor, bus and settings private.
set -euo pipefail
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
uuid=anyspeaker@anyspeaker.local
extension="$temp/data/gnome-shell/extensions/$uuid"
mkdir -p "$extension" "$temp/data/applications"
cp assets/anyspeaker-panel.png "$extension/anyspeaker.png"
cp packaging/linux/gnome/metadata.json "$extension/"
cp packaging/linux/gnome/extension.js "$extension/actual.js"

# Run inside Shell to exercise real Quick Settings widgets and D-Bus activation
# without enabling Shell's unsafe Eval interface or starting audio capture.
cat > "$extension/extension.js" <<'JS'
import Base from './actual.js';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as AppFavorites from 'resource:///org/gnome/shell/ui/appFavorites.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const desktopId = GLib.getenv('TEST_DESKTOP_ID');

function hasDashIcon(actor) {
    return actor.app?.get_id() === desktopId || actor.get_children().some(hasDashIcon);
}

export default class Test extends Base {
    enable() {
        super.enable();
        const settings = Main.panel.statusArea.quickSettings;
        const [button] = this._indicator.quickSettingsItems;
        let phase = 0;
        let activations = 0;
        let service, owner;
        const file = name => GLib.get_home_dir() + '/' + name;
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
            switch (phase) {
            case 0:
                if (!AppFavorites.getAppFavorites().isFavorite(desktopId))
                    throw new Error(`GNOME rejected ${desktopId} as a favorite`);
                if (!hasDashIcon(Main.overview.dash))
                    return GLib.SOURCE_CONTINUE;
                if (!button.get_parent() || !button.gicon || button.toggle_mode || this._panel)
                    throw new Error('Expected only a Quick Settings launcher when stopped');
                settings.menu.open();
                button.emit('clicked', 1);
                if (settings.menu.isOpen || button.checked)
                    throw new Error('Launcher must dismiss the menu and stay unchecked');
                break;
            case 1:
                if (!GLib.file_test(file('started'), GLib.FileTest.EXISTS))
                    return GLib.SOURCE_CONTINUE;
                service = Gio.DBusExportedObject.wrapJSObject(`<node>
                    <interface name="org.kde.StatusNotifierItem"><method name="Activate">
                    <arg type="i" direction="in"/><arg type="i" direction="in"/>
                    </method></interface></node>`, {Activate() { activations++; }});
                service.export(Gio.DBus.session, '/StatusNotifierItem');
                owner = Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.anyspeaker.Window',
                    Gio.BusNameOwnerFlags.NONE, null, null);
                break;
            case 2:
                if (!Main.panel.statusArea[this.uuid])
                    return GLib.SOURCE_CONTINUE;
                button.emit('clicked', 1);
                break;
            case 3:
                if (activations !== 1)
                    return GLib.SOURCE_CONTINUE;
                Main.panel.statusArea[this.uuid].get_first_child().emit('clicked', 1);
                break;
            case 4:
                if (activations !== 2)
                    return GLib.SOURCE_CONTINUE;
                Gio.bus_unown_name(owner);
                service.unexport();
                break;
            case 5:
                if (Main.panel.statusArea[this.uuid])
                    return GLib.SOURCE_CONTINUE;
                if (!button.get_parent())
                    throw new Error('Launcher was removed when AnySpeaker closed');
                let destroyed = false;
                button.connect('destroy', () => { destroyed = true; });
                super.disable();
                if (!destroyed)
                    throw new Error('Launcher survived extension disable');
                super.enable();
                GLib.file_set_contents(file('passed'), 'ok');
                return GLib.SOURCE_REMOVE;
            }
            phase++;
            return GLib.SOURCE_CONTINUE;
        });
    }
}
JS

for id in anyspeaker io.github.hend013.AnySpeaker io.github.hend013.AnySpeaker.AppImage; do
    home="$temp/$id"
    mkdir -m700 "$home"
    cat > "$temp/data/applications/$id.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=AnySpeaker
Icon=$PWD/assets/anyspeaker.png
Exec=touch "$home/started"
DESKTOP
    if ! env -i PATH="$PATH" HOME="$home" XDG_RUNTIME_DIR="$home" XDG_DATA_HOME="$temp/data" \
        XDG_DATA_DIRS=/usr/share XDG_CURRENT_DESKTOP=GNOME GSETTINGS_BACKEND=keyfile TEST_DESKTOP_ID="$id.desktop" \
        GIO_USE_VFS=local LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 dbus-run-session -- bash -eu >"$home/log" 2>&1 <<'SESSION'
gsettings set org.gnome.shell enabled-extensions "['anyspeaker@anyspeaker.local']"
gsettings set org.gnome.shell favorite-apps "['$TEST_DESKTOP_ID']"
gsettings set org.gnome.shell welcome-dialog-last-shown-version '999.0'
gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x800 &
shell=$!
trap 'kill "$shell" 2>/dev/null || true; wait "$shell" || true' EXIT
for i in {1..150}; do
    if [[ -f $HOME/passed ]]; then exit 0; fi
    kill -0 "$shell"
    sleep 0.1
done
exit 1
SESSION
    then
        cat "$home/log" >&2
        exit 1
    fi
    unlink "$temp/data/applications/$id.desktop"
    echo "GNOME Dash, Quick Settings and top bar passed for $id.desktop"
done
