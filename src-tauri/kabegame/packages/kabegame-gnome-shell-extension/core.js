// Kabegame GNOME Shell extension: the part shared by both flavors.
//
// The app builds the installed extension.js from this file and one wrapper. legacy.js is for
// GNOME 42–44 and uses `imports.*`; esm.js is for GNOME 45+ and uses ES modules. The wrapper
// defines Clutter, Gio, GLib, Meta, Shell, Main and loadShellModules() before this code. It also hooks
// KabegameExtension's enable() / disable() into the shell.
// See src-tauri/kabegame/src/wallpaper/manager/gnome/extension.rs.
//
// What it does:
// - Kabegame's wallpaper windows (title "kabegame-wallpaper <slot>") become the desktop wallpaper
//   of a monitor. Slot 0 goes to the primary monitor; Linux has no screen enumeration yet. They
//   are kept sticky, unminimized and at the bottom, sized to the monitor, and follow monitor
//   changes.
//   - GNOME 49+: Meta.Window.set_type(DESKTOP) and hide_from_window_list(), both public since
//     mutter 49.
//   - GNOME 42–48: the shell cannot change a window's type. X11 windows get
//     _NET_WM_WINDOW_TYPE_DESKTOP through xprop; mutter re-reads the property, so the window
//     becomes a real desktop window. Wayland windows stay normal windows kept at the bottom and
//     are filtered out of Alt+Tab and the overview.
// - D-Bus, on the shell's session connection: while enabled it owns BUS_NAME (the app watches it
//   to know the extension is online) and exports app.kabegame.Shell1 at OBJECT_PATH.
// - Pointer: while it manages a wallpaper window it reports the pointer to Kabegame
//   (KabegamePointerReporter), wherever it is, and whether it is over the desktop. The wallpaper
//   window cannot rely on getting the mouse itself: desktop icons (DING on Ubuntu) are another
//   desktop window stacked above it and take all input.
//
// PROTOCOL is the contract version between the extension and the app. Its only source is
// "version" in metadata.json: the app reads it from there at build time, and fills it in below
// when it builds the installed extension.js. Bump it there when the D-Bus contract, the window
// handling or the pointer reporting changes, so that the app offers to reinstall the extension.

const PROTOCOL = Number('@@KABEGAME_PROTOCOL@@');
const BUS_NAME = 'app.kabegame.Shell';
const OBJECT_PATH = '/app/kabegame/Shell';
const WALLPAPER_TITLE = /^kabegame-wallpaper (\d+)$/;

const SHELL_IFACE = `<node>
  <interface name="app.kabegame.Shell1">
    <property name="Protocol" type="u" access="read"/>
    <method name="GetWindowFrame">
      <arg type="s" direction="in" name="title"/>
      <arg type="b" direction="out" name="found"/>
      <arg type="d" direction="out" name="x"/>
      <arg type="d" direction="out" name="y"/>
      <arg type="d" direction="out" name="width"/>
      <arg type="d" direction="out" name="height"/>
    </method>
  </interface>
</node>`;

// Pointer messages go to Kabegame's wallpaper input socket, a datagram socket in
// $XDG_RUNTIME_DIR/<dir>/. The installed app and a dev build each have their own directory; the
// extension sends to whichever exists. Layout and version are those of `Message::parse` in
// src-tauri/kabegame/src/wallpaper/manager/pointer_socket.rs (the Plasma wallpaper plugin sends
// the same messages); POINTER_MESSAGE_VERSION must equal `PROTOCOL_VERSION` there.
const POINTER_MESSAGE_VERSION = 1;
const POINTER_SOCKET_DIRS = ['kabegame', 'kabegame-dev'];
const POINTER_SOCKET_NAME = 'wallpaper-input.sock';
const POINTER_MESSAGE_LEN = 32;
const POINTER_KIND_MOVE = 1;
const POINTER_KIND_BUTTON = 2;
const POINTER_KIND_LEAVE = 3;
// Linux BTN_LEFT, the `button` field of a button message (the app only reads `buttons`)
const POINTER_BTN_LEFT = 0x110;
// A bit in `buttons`: the pointer is not over the desktop (the Plasma plugin never sets it; it
// only reports from the desktop). `OFF_DESKTOP_BIT` in pointer_socket.rs.
const POINTER_OFF_DESKTOP = 0x100;
// A bit in `buttons`: the left button is down but does not count (it was pressed somewhere else, or
// the pointer is not over the desktop). The app uses it to tell that a drag begun in its own
// window is still going on. `FOREIGN_LEFT_BIT` in pointer_socket.rs.
const POINTER_FOREIGN_LEFT = 0x200;
// Polling interval: one frame while the pointer is moving or resting on the desktop, slower once
// it has been still elsewhere for POINTER_STILL_POLLS polls or while the session is locked
const POINTER_INTERVAL_ACTIVE_MS = 16;
const POINTER_INTERVAL_IDLE_MS = 60;
const POINTER_STILL_POLLS = 60;
// How often to look for the sockets again (Kabegame starting or quitting)
const POINTER_SINK_RESCAN_MS = 2000;

// mutter 49 made set_type() / hide_from_window_list() public on Meta.Window
const CAN_SET_WINDOW_TYPE = typeof Meta.Window.prototype.set_type === 'function';

function kabegameLog(message) {
    console.log(`[kabegame] ${message}`);
}

// The wallpaper slot from a window title; null when the window is not one of Kabegame's wallpapers
function wallpaperSlot(window) {
    const title = window ? window.get_title() : null;
    const match = title ? WALLPAPER_TITLE.exec(title) : null;
    return match ? Number(match[1]) : null;
}

// Recomputed on every placement: monitors come and go, and the primary one can change
function wallpaperMonitor(slot) {
    const primary = Main.layoutManager.primaryIndex;
    if (slot === 0)
        return primary;
    return slot < global.display.get_n_monitors() ? slot : primary;
}

function callerPid(sender) {
    return new Promise((resolve, reject) => {
        Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'GetConnectionUnixProcessID', new GLib.Variant('(s)', [sender]), new GLib.VariantType('(u)'),
            Gio.DBusCallFlags.NONE, -1, null, (connection, result) => {
                try {
                    resolve(connection.call_finish(result).deepUnpack()[0]);
                } catch (e) {
                    reject(e);
                }
            });
    });
}

// app.kabegame.Shell1. GetWindowFrame only answers about the caller's own windows: the window must
// belong to the process behind the calling D-Bus connection.
class KabegameShellService {
    get Protocol() {
        return PROTOCOL;
    }

    async GetWindowFrameAsync([title], invocation) {
        try {
            const pid = await callerPid(invocation.get_sender());
            const window = global.display.list_all_windows().find(w =>
                w.get_title() === title && w.get_pid() === pid && !w.minimized);
            if (!window) {
                invocation.return_value(new GLib.Variant('(bdddd)', [false, 0, 0, 0, 0]));
                return;
            }
            const frame = window.get_frame_rect();
            invocation.return_value(
                new GLib.Variant('(bdddd)', [true, frame.x, frame.y, frame.width, frame.height]));
        } catch (e) {
            invocation.return_dbus_error('app.kabegame.Shell1.Error.Failed', `${e}`);
        }
    }
}

// GNOME 42–48 on X11: turn the window into a desktop window by setting its window type property.
// mutter re-reads _NET_WM_WINDOW_TYPE on change. Desktop windows sit in the desktop layer, skip the
// taskbar and are left out of Alt+Tab and the overview.
function markX11Desktop(window) {
    if (window.get_client_type() !== Meta.WindowClientType.X11)
        return;
    // X11 windows are described as "0x<xid>"
    const xid = /^0x[0-9a-fA-F]+/.exec(window.get_description() || '');
    if (!xid)
        return;
    try {
        Gio.Subprocess.new(['xprop', '-id', xid[0], '-f', '_NET_WM_WINDOW_TYPE', '32a',
            '-set', '_NET_WM_WINDOW_TYPE', '_NET_WM_WINDOW_TYPE_DESKTOP'], Gio.SubprocessFlags.NONE);
    } catch (e) {
        kabegameLog(`xprop failed, the wallpaper stays a normal window: ${e}`);
    }
}

class KabegameManagedWindow {
    constructor(window) {
        this.window = window;
        this.signals = [
            window.connect_after('raised', () => this.window.lower()),
            window.connect('position-changed', () => this.place()),
            window.connect('size-changed', () => this.place()),
            window.connect('notify::minimized', () => {
                if (this.window.minimized)
                    this.window.unminimize();
            }),
        ];
        this.apply();
    }

    apply() {
        const window = this.window;
        if (CAN_SET_WINDOW_TYPE) {
            window.set_type(Meta.WindowType.DESKTOP);
            window.hide_from_window_list();
        } else {
            markX11Desktop(window);
        }
        window.stick();
        if (window.minimized)
            window.unminimize();
        this.place();
        window.lower();
    }

    place() {
        const slot = wallpaperSlot(this.window);
        if (slot === null)
            return;
        const rect = global.display.get_monitor_geometry(wallpaperMonitor(slot));
        const frame = this.window.get_frame_rect();
        if (frame.x !== rect.x || frame.y !== rect.y || frame.width !== rect.width || frame.height !== rect.height)
            this.window.move_resize_frame(false, rect.x, rect.y, rect.width, rect.height);
    }

    release() {
        for (const id of this.signals)
            this.window.disconnect(id);
        this.signals = [];
    }
}

// True when the pointer is over shell chrome (top bar, dock, ...). Chrome is made of shell actors,
// not windows, so it is found by picking: an actor that is neither the stage nor inside one of the
// window groups belongs to the shell's own UI.
function pointerOverChrome(x, y) {
    let actor;
    try {
        actor = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, x, y);
    } catch (e) {
        return false;
    }
    if (!actor || actor === global.stage)
        return false;
    for (; actor; actor = actor.get_parent()) {
        if (actor === global.window_group || actor === global.top_window_group)
            return false;
    }
    return true;
}

// True when what is under the pointer is the desktop: no overview, lock screen or shell dialog,
// the topmost window at that point is a desktop window (a Kabegame wallpaper, or the desktop icons
// above it) or there is none, and the pointer is not over shell chrome.
function pointerOnDesktop(x, y, isWallpaper) {
    if (Main.overview?.visible)
        return false;
    if (Main.actionMode !== undefined && Main.actionMode !== Shell.ActionMode.NORMAL)
        return false;
    // Bottom to top; actors of minimized windows and of windows on other workspaces are hidden
    const actors = global.get_window_actors();
    for (let i = actors.length - 1; i >= 0; i--) {
        const window = actors[i].get_meta_window();
        if (!window || !actors[i].visible || window.minimized)
            continue;
        const rect = window.get_frame_rect();
        if (x < rect.x || y < rect.y || x >= rect.x + rect.width || y >= rect.y + rect.height)
            continue;
        if (!isWallpaper(window) && window.get_window_type() !== Meta.WindowType.DESKTOP)
            return false;
        break;
    }
    return !pointerOverChrome(x, y);
}

// The lock screen covers everything: there is nothing to follow the pointer for
function sessionLocked() {
    return Main.sessionMode?.isLocked === true;
}

// Reports the pointer to Kabegame, which injects it into the wallpaper's page. It behaves like
// Kabegame's cursor polling on Windows: the wallpaper follows the pointer wherever it is, over other
// windows too, and only clicks need the pointer to be over the desktop. The shell is the only place
// that can read the pointer everywhere, on X11 and on Wayland; there are no events to listen to
// (input over client windows does not reach the stage), so it polls global.get_pointer().
// - One message per wallpaper window and change: the position inside that window's frame as 0..1
//   (may be outside) and the global position, with the buttons held.
// - Buttons only count over the desktop. Elsewhere the message carries POINTER_OFF_DESKTOP and no
//   buttons, so the app moves the wallpaper's pointer without clicking.
// - A press that started somewhere else and is dragged onto the desktop is not reported as held
//   (`foreign`); a press that started on the desktop stays reported while it is dragged over other
//   windows, until it is released. A left button that is down but not reported as held is flagged
//   with POINTER_FOREIGN_LEFT.
// - A leave message when the session gets locked.
class KabegamePointerReporter {
    constructor(windows, isWallpaper) {
        this.windows = windows;
        this.isWallpaper = isWallpaper;
        this.timer = 0;
        this.interval = 0;
        this.socket = null;
        this.sinks = [];
        this.sinksAt = 0;
        // The last reported state: {x, y, held, buttons, onDesktop}; null before the first report
        // and while the session is locked
        this.last = null;
        this.foreign = 0;
        this.still = 0;
    }

    start() {
        if (!this.timer)
            this.schedule(POINTER_INTERVAL_ACTIVE_MS);
    }

    stop() {
        if (this.timer)
            GLib.source_remove(this.timer);
        this.timer = 0;
        this.interval = 0;
        this.leave();
        try {
            this.socket?.close();
        } catch (e) {
            // already closed
        }
        this.socket = null;
        this.sinks = [];
        this.sinksAt = 0;
    }

    schedule(interval) {
        this.interval = interval;
        this.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, interval, () => {
            let wanted = POINTER_INTERVAL_IDLE_MS;
            try {
                wanted = this.poll();
            } catch (e) {
                kabegameLog(`pointer poll failed: ${e}`);
            }
            if (wanted === this.interval)
                return GLib.SOURCE_CONTINUE;
            this.schedule(wanted);
            return GLib.SOURCE_REMOVE;
        });
    }

    // Returns the interval until the next poll
    poll() {
        if (sessionLocked()) {
            this.leave();
            return POINTER_INTERVAL_IDLE_MS;
        }
        const [x, y, modifiers] = global.get_pointer();
        const held = (modifiers & Clutter.ModifierType.BUTTON1_MASK ? 1 : 0) |
            (modifiers & Clutter.ModifierType.BUTTON3_MASK ? 2 : 0) |
            (modifiers & Clutter.ModifierType.BUTTON2_MASK ? 4 : 0);
        if (this.last !== null && this.last.x === x && this.last.y === y && this.last.held === held) {
            this.still++;
            // Over the desktop the next thing may be a click, and a click shorter than the poll
            // interval is never seen: only slow down where buttons do not count
            return this.still > POINTER_STILL_POLLS && !this.last.onDesktop
                ? POINTER_INTERVAL_IDLE_MS : POINTER_INTERVAL_ACTIVE_MS;
        }
        this.still = 0;
        const wasOnDesktop = this.last !== null && this.last.onDesktop;
        // A press that began on the desktop keeps counting while it is dragged anywhere
        const dragging = wasOnDesktop && (this.last.buttons & 1) !== 0 && (held & 1) !== 0;
        const onDesktop = dragging || pointerOnDesktop(x, y, this.isWallpaper);
        // Buttons already down when the pointer gets to the desktop belong to wherever they were pressed
        this.foreign = onDesktop && wasOnDesktop ? this.foreign & held : held;
        const buttons = onDesktop ? held & ~this.foreign : 0;
        const kind = this.last !== null && this.last.buttons !== buttons ? POINTER_KIND_BUTTON : POINTER_KIND_MOVE;
        const flags = (onDesktop ? buttons : POINTER_OFF_DESKTOP) |
            ((held & 1) !== 0 && (buttons & 1) === 0 ? POINTER_FOREIGN_LEFT : 0);
        for (const window of this.windows()) {
            const slot = wallpaperSlot(window);
            const rect = window.get_frame_rect();
            if (slot === null || rect.width <= 0 || rect.height <= 0)
                continue;
            this.send(kind, slot, (x - rect.x) / rect.width, (y - rect.y) / rect.height, flags, x, y);
        }
        this.last = {x, y, held, buttons, onDesktop};
        return POINTER_INTERVAL_ACTIVE_MS;
    }

    leave() {
        if (this.last === null)
            return;
        this.last = null;
        this.foreign = 0;
        this.still = 0;
        for (const window of this.windows()) {
            const slot = wallpaperSlot(window);
            if (slot !== null)
                this.send(POINTER_KIND_LEAVE, slot, 0, 0, 0, 0, 0);
        }
    }

    send(kind, slot, x, y, buttons, globalX, globalY) {
        const sinks = this.currentSinks();
        if (sinks.length === 0)
            return;
        const bytes = new Uint8Array(POINTER_MESSAGE_LEN);
        const view = new DataView(bytes.buffer);
        view.setUint16(0, POINTER_MESSAGE_VERSION, true);
        view.setUint16(2, kind, true);
        view.setUint32(4, slot, true);
        view.setFloat32(8, x, true);
        view.setFloat32(12, y, true);
        view.setUint32(16, kind === POINTER_KIND_BUTTON ? POINTER_BTN_LEFT : 0, true);
        view.setUint32(20, buttons, true);
        view.setFloat32(24, globalX, true);
        view.setFloat32(28, globalY, true);
        for (const address of sinks) {
            try {
                this.socket.send_to(address, bytes, null);
            } catch (e) {
                // Nobody is listening (Kabegame quit) or the buffer is full: drop it
            }
        }
    }

    // The sockets that exist right now, as addresses
    currentSinks() {
        const now = GLib.get_monotonic_time() / 1000;
        if (this.socket !== null && now - this.sinksAt < POINTER_SINK_RESCAN_MS)
            return this.sinks;
        this.sinksAt = now;
        try {
            if (this.socket === null) {
                this.socket = Gio.Socket.new(Gio.SocketFamily.UNIX, Gio.SocketType.DATAGRAM,
                    Gio.SocketProtocol.DEFAULT);
                this.socket.set_blocking(false);
            }
            this.sinks = POINTER_SOCKET_DIRS
                .map(dir => GLib.build_filenamev([GLib.get_user_runtime_dir(), dir, POINTER_SOCKET_NAME]))
                .filter(path => GLib.file_test(path, GLib.FileTest.EXISTS))
                .map(path => Gio.UnixSocketAddress.new(path));
        } catch (e) {
            kabegameLog(`cannot reach the wallpaper input socket: ${e}`);
            this.sinks = [];
        }
        return this.sinks;
    }
}

// GNOME 42–48: keep wallpaper windows that are still normal windows (Wayland) out of Alt+Tab and
// the overview. Every override checks that the method exists, and disable() restores the original.
class KabegameListFilter {
    constructor(isWallpaper) {
        this.isWallpaper = isWallpaper;
        this.restorers = [];
        this.disabled = false;
    }

    enable() {
        const isWallpaper = this.isWallpaper;
        this.override(Meta.Display.prototype, 'get_tab_list', original => function (...args) {
            return original.apply(this, args).filter(window => !isWallpaper(window));
        });
        // The overview takes a Meta.Window in workspace.js and a window actor in some versions of
        // workspaceThumbnail.js
        const overviewFilter = original => function (window, ...rest) {
            const metaWindow = window && typeof window.get_meta_window === 'function'
                ? window.get_meta_window() : window;
            return !isWallpaper(metaWindow) && original.call(this, window, ...rest);
        };
        loadShellModules().then(modules => {
            if (this.disabled)
                return;
            this.override(modules.workspace?.Workspace?.prototype, '_isOverviewWindow', overviewFilter);
            this.override(modules.workspaceThumbnail?.WorkspaceThumbnail?.prototype, '_isOverviewWindow',
                overviewFilter);
        }).catch(e => kabegameLog(`cannot patch the overview: ${e}`));
    }

    override(target, name, wrap) {
        if (!target || typeof target[name] !== 'function')
            return;
        const original = target[name];
        target[name] = wrap(original);
        this.restorers.push(() => {
            target[name] = original;
        });
    }

    disable() {
        this.disabled = true;
        for (const restore of this.restorers.reverse())
            restore();
        this.restorers = [];
    }
}

class KabegameExtension {
    enable() {
        this.managed = new Map();
        this.watched = new Map();
        this.listFilter = CAN_SET_WINDOW_TYPE ? null : new KabegameListFilter(window => this.managed.has(window));
        this.listFilter?.enable();
        this.pointer = new KabegamePointerReporter(() => this.managed.keys(), window => this.managed.has(window));

        this.mapId = global.window_manager.connect_after('map', (_wm, actor) => this.consider(actor.get_meta_window()));
        // Titles can arrive after the window is created
        this.createdId = global.display.connect('window-created', (_display, window) => this.watch(window));
        for (const actor of global.get_window_actors()) {
            this.watch(actor.get_meta_window());
            this.consider(actor.get_meta_window());
        }
        // Resolution changes, hotplug, primary monitor changes
        this.monitorsId = Main.layoutManager.connect('monitors-changed', () => {
            for (const managed of this.managed.values())
                managed.place();
        });

        this.service = Gio.DBusExportedObject.wrapJSObject(SHELL_IFACE, new KabegameShellService());
        this.service.export(Gio.DBus.session, OBJECT_PATH);
        this.nameId = Gio.bus_own_name_on_connection(Gio.DBus.session, BUS_NAME, Gio.BusNameOwnerFlags.NONE,
            null, null);
        kabegameLog(`enabled (protocol ${PROTOCOL}, ${CAN_SET_WINDOW_TYPE ? 'desktop window type' : 'kept at the bottom'})`);
    }

    disable() {
        this.pointer.stop();
        this.pointer = null;
        Gio.bus_unown_name(this.nameId);
        this.service.unexport();
        this.service = null;
        Main.layoutManager.disconnect(this.monitorsId);
        global.window_manager.disconnect(this.mapId);
        global.display.disconnect(this.createdId);
        for (const [window, ids] of this.watched) {
            for (const id of ids)
                window.disconnect(id);
        }
        this.watched.clear();
        for (const managed of this.managed.values())
            managed.release();
        this.managed.clear();
        this.listFilter?.disable();
        this.listFilter = null;
    }

    // Follows title changes (and forgets the window when it goes away)
    watch(window) {
        if (!window || this.watched.has(window))
            return;
        this.watched.set(window, [
            window.connect('notify::title', () => this.consider(window)),
            window.connect('unmanaged', () => this.forget(window)),
        ]);
    }

    forget(window) {
        for (const id of this.watched.get(window) ?? [])
            window.disconnect(id);
        this.watched.delete(window);
        this.managed.get(window)?.release();
        this.managed.delete(window);
        if (this.managed.size === 0)
            this.pointer?.stop();
    }

    consider(window) {
        if (!window || this.managed.has(window) || wallpaperSlot(window) === null || !window.get_compositor_private())
            return;
        kabegameLog(`managing "${window.get_title()}" (pid ${window.get_pid()})`);
        this.watch(window);
        this.managed.set(window, new KabegameManagedWindow(window));
        this.pointer.start();
    }
}
