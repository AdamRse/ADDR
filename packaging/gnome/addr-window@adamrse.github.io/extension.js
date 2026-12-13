// Extension GNOME Shell d'ADDR : signale la fenêtre active au démon addrd (D-Bus de session).
// Installée par le paquet, activée par addrd lui-même (org.gnome.Shell.Extensions).
// Pilotée par l'événement notify::focus-window : aucun polling. Ne fait rien tant que
// addrd est absent ; à son arrivée, lui signale la fenêtre déjà active.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const BUS_NAME = "io.github.adamrse.Addr";
const OBJECT_PATH = "/io/github/adamrse/Addr";
const INTERFACE = "io.github.adamrse.Addr1";

// Fenêtres d'application ; les autres (panneau, menu, notification) gardent le Loadout.
const APP_TYPES = [
    Meta.WindowType.NORMAL,
    Meta.WindowType.DIALOG,
    Meta.WindowType.MODAL_DIALOG,
    Meta.WindowType.UTILITY,
];

export default class AddrWindowExtension extends Extension {
    enable() {
        this._last = null;
        this._present = false;
        this._focusId = global.display.connect('notify::focus-window', () => this._report());
        this._watchId = Gio.bus_watch_name(Gio.BusType.SESSION, BUS_NAME,
            Gio.BusNameWatcherFlags.NONE,
            () => {
                this._present = true;
                this._last = null;
                this._report();
            },
            () => {
                this._present = false;
            });
    }

    disable() {
        global.display.disconnect(this._focusId);
        Gio.bus_unwatch_name(this._watchId);
        this._focusId = 0;
        this._watchId = 0;
    }

    _report() {
        if (!this._present)
            return;
        const window = global.display.focus_window;
        const type = window ? window.get_window_type() : null;
        if (window && type !== Meta.WindowType.DESKTOP && !APP_TYPES.includes(type))
            return;
        // Aucune fenêtre ou bureau : classe vide (le démon revient au Loadout de base).
        const app = window && type !== Meta.WindowType.DESKTOP;
        const cls = app ? window.get_wm_class() ?? "" : "";
        const name = app ? window.get_wm_class_instance() ?? cls : "";
        const key = `${cls}\n${name}`;
        if (key === this._last)
            return;
        this._last = key;
        Gio.DBus.session.call(BUS_NAME, OBJECT_PATH, INTERFACE, "WindowActivated",
            new GLib.Variant('(ss)', [cls, name]), null, Gio.DBusCallFlags.NO_AUTO_START,
            -1, null, (conn, res) => {
                try {
                    conn.call_finish(res);
                } catch (e) {
                    console.debug(`ADDR: ${e.message}`);
                }
            });
    }
}
