import Atk from 'gi://Atk';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as QuickSettings from 'resource:///org/gnome/shell/ui/quickSettings.js';

export default class AnySpeaker extends Extension {
    enable() {
        this._icon = Gio.FileIcon.new(this.dir.get_child('anyspeaker.png'));
        const settings = Main.panel.statusArea.quickSettings;
        if (settings?.addExternalIndicator) {
            // This shortcut leaves the current audio session alone.
            this._indicator = new QuickSettings.SystemIndicator();
            const shortcut = new QuickSettings.QuickToggle({
                title: 'AnySpeaker',
                gicon: this._icon,
                toggle_mode: false,
                accessible_role: Atk.Role.PUSH_BUTTON,
                accessible_name: 'Open AnySpeaker',
            });
            shortcut.connect('clicked', () => {
                settings.menu.close();
                this._activate();
            });
            this._indicator.quickSettingsItems.push(shortcut);
            settings.addExternalIndicator(this._indicator);
        }
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, 'org.anyspeaker.Window',
            Gio.BusNameWatcherFlags.NONE,
            (bus, name, owner) => this._show(bus, owner),
            () => this._hide());
    }

    _show(bus, owner) {
        this._hide();
        this._running = {bus, owner};
        const panel = new PanelMenu.Button(0, 'AnySpeaker', true);
        panel.can_focus = false;
        const button = new St.Button({
            child: new St.Icon({
                gicon: this._icon,
                icon_size: 20,
            }),
            can_focus: true,
            accessible_name: 'Show AnySpeaker',
        });
        button.connect('clicked', () => this._activate());
        panel.add_child(button);
        panel.connect('destroy', () => { this._panel = null; });
        Main.panel.addToStatusArea(this.uuid, panel);
        this._panel = panel;
    }

    _activate() {
        if (!this._running) {
            const apps = Shell.AppSystem.get_default();
            const app = apps.lookup_app('anyspeaker.desktop') ??
                apps.lookup_app('io.github.hend013.AnySpeaker.desktop') ??
                apps.lookup_app('io.github.hend013.AnySpeaker.AppImage.desktop');
            if (app)
                app.activate();
            else
                Main.notifyError('AnySpeaker', 'Install the AnySpeaker application launcher first.');
            return;
        }

        const {bus, owner} = this._running;
        // Activate from Shell with the click's timestamp. Wayland may reject
        // a focus request made by a background application on its own.
        const time = global.get_current_time();
        bus.call('org.freedesktop.DBus', '/org/freedesktop/DBus',
            'org.freedesktop.DBus', 'GetConnectionUnixProcessID',
            new GLib.Variant('(s)', [owner]), null,
            Gio.DBusCallFlags.NO_AUTO_START, 1500, null, (connection, result) => {
                try {
                    const [pid] = connection.call_finish(result).deepUnpack();
                    if (this._running?.owner !== owner)
                        return;
                    // Flatpak can report the D-Bus proxy's PID. In that case
                    // Shell can still identify the real window by desktop ID.
                    const window = global.get_window_actors()
                        .map(actor => actor.meta_window)
                        .find(w => w?.get_pid() === pid && !w.skip_taskbar) ??
                        Shell.AppSystem.get_default().lookup_app('io.github.hend013.AnySpeaker.desktop')
                            ?.get_windows().find(w => !w.skip_taskbar);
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
        this._running = null;
        this._panel?.destroy();
        this._panel = null;
    }

    disable() {
        Gio.bus_unwatch_name(this._watch);
        this._hide();
        if (this._indicator) {
            for (const item of this._indicator.quickSettingsItems)
                item.destroy();
            this._indicator.destroy();
            this._indicator = null;
        }
        this._icon = null;
    }
}
