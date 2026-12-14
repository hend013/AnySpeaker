import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

export default class AnySpeaker extends Extension {
    enable() {
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, 'org.anyspeaker.Window',
            Gio.BusNameWatcherFlags.NONE,
            (bus, name, owner) => this._show(bus, owner),
            () => this._hide());
    }

    _show(bus, owner) {
        this._hide();
        const panel = new PanelMenu.Button(0, 'AnySpeaker', true);
        panel.can_focus = false;
        const button = new St.Button({
            child: new St.Icon({
                gicon: Gio.FileIcon.new(this.dir.get_child('anyspeaker.png')),
                icon_size: 20,
            }),
            can_focus: true,
            accessible_name: 'Show AnySpeaker',
        });
        button.connect('clicked', () => this._activate(bus, owner));
        panel.add_child(button);
        Main.panel.addToStatusArea(this.uuid, panel);
        this._panel = panel;
    }

    _activate(bus, owner) {
        // Activate from Shell with the click's timestamp. Wayland may reject
        // a focus request made by a background application on its own.
        const time = global.get_current_time();
        bus.call('org.freedesktop.DBus', '/org/freedesktop/DBus',
            'org.freedesktop.DBus', 'GetConnectionUnixProcessID',
            new GLib.Variant('(s)', [owner]), null,
            Gio.DBusCallFlags.NO_AUTO_START, 1500, null, (connection, result) => {
                try {
                    const [pid] = connection.call_finish(result).deepUnpack();
                    const window = global.get_window_actors()
                        .map(actor => actor.meta_window)
                        .find(w => w?.get_pid() === pid && !w.skip_taskbar);
                    if (window) {
                        Main.activateWindow(window, time);
                        return;
                    }
                    connection.call(owner, '/StatusNotifierItem', 'org.kde.StatusNotifierItem',
                        'Activate', new GLib.Variant('(ii)', [0, 0]), null,
                        Gio.DBusCallFlags.NO_AUTO_START, 1500, null, null);
                } catch (error) {
                    console.warn(`Could not show AnySpeaker: ${error.message}`);
                }
            });
    }

    _hide() {
        this._panel?.destroy();
        this._panel = null;
    }

    disable() {
        Gio.bus_unwatch_name(this._watch);
        this._hide();
    }
}
