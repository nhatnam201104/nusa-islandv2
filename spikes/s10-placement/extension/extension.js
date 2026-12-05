// S10 spike: ghim cửa sổ GTK4 của client lên trên top bar và đo hành vi xếp lớp.
// Chạy tự động một kịch bản, ghi report.json + ảnh chụp vào NUSA_SPIKE_OUT rồi dừng.
// Đây là code thử, không phải code sản phẩm.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Config from 'resource:///org/gnome/shell/misc/config.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const TAG = '[nusa-s10]';
const SETTLE_MS = 700;
const WINDOW_WAIT_MS = 15000;
const SHOT_HEIGHT = 240;
const PILL_PROBE_Y = 18;

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');

export default class S10Spike extends Extension {
    enable() {
        this._outDir = GLib.getenv('NUSA_SPIKE_OUT') ??
            GLib.build_filenamev([GLib.get_user_cache_dir(), 'nusa-island-s10']);
        GLib.mkdir_with_parents(this._outDir, 0o755);
        this._timeouts = new Set();
        this._signals = [];
        this._clients = [];
        this._probes = [];
        this._raiseCount = 0;
        this._notch = null;

        this._run().catch(e => this._log(`scenario failed: ${e.message}\n${e.stack}`))
            .finally(() => this._finish());
    }

    disable() {
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this._restoreNotchActor();
        this._clients.forEach(c => c.get_subprocess()?.force_exit());
        this._clients = [];
        this._notch = null;
    }

    // ---------- kịch bản ----------

    async _run() {
        await this._waitForStartup();
        const notch = await this._spawnAndWait('--notch');
        this._notch = notch;
        await this._probe('0-mapped-default');

        this._pinWindow(notch, Meta.WindowType.NORMAL);
        await this._probe('1-pinned-normal-type');

        this._pinWindow(notch, Meta.WindowType.DOCK);
        await this._probe('2-pinned-dock-type');

        this._moveActorAbovePanel();
        await this._probe('3-actor-above-panel-noguard');

        const plain = await this._spawnAndWait('--plain');
        Main.activateWindow(plain);
        await this._probe('4-plain-opened-noguard');

        this._installRestackGuard();
        this._moveActorAbovePanel();
        this._startFrameWatch();
        await this._probe('5-guard-installed');

        notch.focus(global.get_current_time());
        Main.activateWindow(plain);
        await this._probe('6-plain-reactivated-guard');

        plain.make_fullscreen();
        await this._probe('7-plain-fullscreen');
        plain.unmake_fullscreen();
        await this._probe('8-plain-unfullscreen');

        await this._switchWorkspace(1);
        await this._probe('9-workspace-1');
        await this._switchWorkspace(0);
        await this._probe('10-workspace-0');

        Main.overview.show();
        await this._probe('11-overview', {fullScreen: true, extraWaitMs: 1200});
        Main.overview.hide();
        await this._probe('12-overview-closed', {extraWaitMs: 800});

        const second = await this._spawnAndWait('--plain');
        Main.activateWindow(second);
        await this._probe('13-second-plain-with-guard');
    }

    // Đếm số khung hình được vẽ trong lúc notch KHÔNG nằm trên panel (tức là bị nháy mất).
    _startFrameWatch() {
        this._frames = {painted: 0, belowPanel: 0, firstBadLabel: null};
        const id = global.stage.connect('before-paint', () => {
            this._frames.painted++;
            const actor = this._notch?.get_compositor_private();
            const {uiGroup, panelBox} = Main.layoutManager;
            if (!actor || actor.get_parent() !== uiGroup)
                return this._markBadFrame();
            const children = uiGroup.get_children();
            if (children.indexOf(actor) < children.indexOf(panelBox))
                this._markBadFrame();
        });
        this._signals.push([global.stage, id]);
    }

    _markBadFrame() {
        this._frames.belowPanel++;
        this._frames.firstBadLabel ??= this._probes.at(-1)?.label ?? 'start';
    }

    async _waitForStartup() {
        if (Main.layoutManager._startingUp) {
            await new Promise(resolve => {
                const id = Main.layoutManager.connect('startup-complete', () => {
                    Main.layoutManager.disconnect(id);
                    resolve();
                });
            });
        }
        if (Main.overview.visible)
            Main.overview.hide();
        await this._sleep(SETTLE_MS);
    }

    // ---------- client ----------

    _spawnAndWait(mode) {
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        const argv = ['python3', '-I', GLib.build_filenamev([this.path, 'client.py']), mode];
        const client = Meta.WaylandClient.new_subprocess(global.context, launcher, argv);
        this._clients.push(client);
        this._log(`spawned ${mode} pid=${client.get_subprocess().get_identifier()}`);
        return this._waitForWindowOf(client, mode);
    }

    _waitForWindowOf(client, mode) {
        return new Promise((resolve, reject) => {
            const timeoutId = this._timeout(WINDOW_WAIT_MS, () => {
                global.display.disconnect(createdId);
                reject(new Error(`no window from ${mode} within ${WINDOW_WAIT_MS} ms`));
            });
            const createdId = global.display.connect('window-created', (_d, win) => {
                if (!client.owns_window(win))
                    return;
                global.display.disconnect(createdId);
                this._whenFirstFrame(win, () => {
                    this._clearTimeout(timeoutId);
                    resolve(win);
                });
            });
        });
    }

    _whenFirstFrame(win, callback) {
        const actor = win.get_compositor_private();
        if (!actor) {
            const id = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
                this._whenFirstFrame(win, callback);
                return GLib.SOURCE_REMOVE;
            });
            this._timeouts.add(id);
            return;
        }
        const frameId = actor.connect('first-frame', () => {
            actor.disconnect(frameId);
            callback();
        });
    }

    _clientOf(win) {
        return this._clients.find(c => c.owns_window(win)) ?? null;
    }

    // ---------- ghim vị trí ----------

    _pinWindow(win, windowType) {
        win.set_type?.(windowType);
        const client = this._clientOf(win);
        if (win.hide_from_window_list)
            win.hide_from_window_list();
        else
            client?.hide_from_window_list(win);
        win.stick();
        win.make_above();
        const monitor = Main.layoutManager.primaryMonitor;
        const rect = win.get_frame_rect();
        const x = monitor.x + Math.round((monitor.width - rect.width) / 2);
        win.move_frame(true, x, monitor.y);
    }

    _moveActorAbovePanel() {
        const actor = this._notch?.get_compositor_private();
        if (!actor)
            return;
        const {uiGroup, panelBox} = Main.layoutManager;
        const parent = actor.get_parent();
        if (parent !== uiGroup) {
            parent?.remove_child(actor);
            uiGroup.add_child(actor);
        }
        uiGroup.set_child_above_sibling(actor, panelBox);
        this._raiseCount++;
    }

    _installRestackGuard() {
        const id = global.display.connect('restacked', () => this._moveActorAbovePanel());
        this._signals.push([global.display, id]);
    }

    _restoreNotchActor() {
        const actor = this._notch?.get_compositor_private();
        if (!actor || actor.get_parent() === global.window_group)
            return;
        actor.get_parent()?.remove_child(actor);
        global.window_group.add_child(actor);
    }

    async _switchWorkspace(index) {
        const manager = global.workspace_manager;
        const ws = manager.get_workspace_by_index(index) ?? manager.append_new_workspace(false, global.get_current_time());
        ws.activate(global.get_current_time());
        await this._sleep(SETTLE_MS);
    }

    // ---------- đo ----------

    async _probe(label, {fullScreen = false, extraWaitMs = 0} = {}) {
        await this._sleep(SETTLE_MS + extraWaitMs);
        const win = this._notch;
        const actor = win?.get_compositor_private();
        const {uiGroup, panelBox} = Main.layoutManager;
        const monitor = Main.layoutManager.primaryMonitor;
        const children = uiGroup.get_children();
        const rect = win?.get_frame_rect();
        const probeX = rect ? rect.x + Math.round(rect.width / 2) : monitor.x + monitor.width / 2;
        const picked = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, probeX, monitor.y + PILL_PROBE_Y);
        const record = {
            label,
            frameRect: rect ? {x: rect.x, y: rect.y, w: rect.width, h: rect.height} : null,
            windowType: win?.get_window_type(),
            skipTaskbar: win?.skip_taskbar,
            above: win?.is_above(),
            onAllWorkspaces: win?.is_on_all_workspaces(),
            trackedApp: win ? Shell.WindowTracker.get_default().get_window_app(win)?.get_id() ?? null : null,
            inAltTabList: win ? global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null).includes(win) : null,
            actorParent: actor?.get_parent()?.get_name?.() || actor?.get_parent()?.constructor?.name || null,
            actorVisible: actor?.visible ?? null,
            actorMapped: actor?.mapped ?? null,
            actorIndexInUiGroup: actor ? children.indexOf(actor) : null,
            panelIndexInUiGroup: children.indexOf(panelBox),
            panelVisible: panelBox.visible,
            pickOwner: this._describePick(picked, actor),
            restackRaises: this._raiseCount,
            frames: this._frames ? {...this._frames} : null,
            overviewVisible: Main.overview.visible,
            activeWorkspace: global.workspace_manager.get_active_workspace_index(),
        };
        record.screenshot = await this._shoot(label, fullScreen ? monitor.height : SHOT_HEIGHT);
        this._probes.push(record);
        this._log(JSON.stringify(record));
    }

    _describePick(picked, notchActor) {
        if (!picked)
            return 'none';
        if (notchActor?.contains(picked))
            return 'notch';
        if (Main.layoutManager.panelBox.contains(picked))
            return `panel:${picked.get_name?.() || picked.constructor.name}`;
        return `${picked.get_name?.() || picked.constructor.name}`;
    }

    async _shoot(label, height) {
        const monitor = Main.layoutManager.primaryMonitor;
        const path = GLib.build_filenamev([this._outDir, `${label}.png`]);
        try {
            const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot_area(monitor.x, monitor.y, monitor.width, height, stream);
            stream.close(null);
            return path;
        } catch (e) {
            this._log(`screenshot ${label} failed: ${e.message}`);
            return null;
        }
    }

    _finish() {
        const report = {
            shellVersion: Config.PACKAGE_VERSION,
            monitor: (({x, y, width, height}) => ({x, y, width, height}))(Main.layoutManager.primaryMonitor),
            panelHeight: Main.layoutManager.panelBox.height,
            probes: this._probes,
        };
        const path = GLib.build_filenamev([this._outDir, 'report.json']);
        GLib.file_set_contents(path, JSON.stringify(report, null, 2));
        this._log(`report written: ${path}`);
    }

    // ---------- tiện ích ----------

    _sleep(ms) {
        return new Promise(resolve => this._timeout(ms, resolve));
    }

    _timeout(ms, callback) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._timeouts.delete(id);
            callback();
            return GLib.SOURCE_REMOVE;
        });
        this._timeouts.add(id);
        return id;
    }

    _clearTimeout(id) {
        if (this._timeouts.delete(id))
            GLib.source_remove(id);
    }

    _log(message) {
        console.log(`${TAG} ${message}`);
    }
}
