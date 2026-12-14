import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

export default class AnySpeaker extends Extension {
    enable() {
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, 'org.anyspeaker.Stream',
            Gio.BusNameWatcherFlags.NONE,
            (bus, name, owner) => this._show(bus, owner),
            () => this._hide());
    }

    _show(bus, owner) {
        this._hide();
        const panel = new PanelMenu.Button(0, 'AnySpeaker', true);
        panel.can_focus = false;
        const icons = new St.BoxLayout({style_class: 'panel-status-menu-box'});
        icons.add_child(new St.Icon({
            gicon: Gio.FileIcon.new(this.dir.get_child('anyspeaker.png')),
            icon_size: 20,
        }));
        icons.add_child(new St.Icon({
            icon_name: 'media-playback-stop-symbolic',
            icon_size: 14,
        }));
        const button = new St.Button({
            child: icons,
            can_focus: true,
            accessible_name: 'Stop AnySpeaker streaming',
        });
        button.connect('clicked', () => {
            bus.call(owner, '/StatusNotifierItem', 'org.kde.StatusNotifierItem',
                'Activate', new GLib.Variant('(ii)', [0, 0]), null,
                Gio.DBusCallFlags.NO_AUTO_START, 1500, null, (connection, result) => {
                    try {
                        connection.call_finish(result);
                    } catch (error) {
                        console.warn(`Could not stop AnySpeaker: ${error.message}`);
                    }
                });
        });
        panel.add_child(button);
        Main.panel.addToStatusArea(this.uuid, panel);
        this._panel = panel;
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
