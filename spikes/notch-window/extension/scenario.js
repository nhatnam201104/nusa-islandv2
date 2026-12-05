// Kịch bản tự động cho chế độ headless: chạy từng bước, đo và chụp ảnh, ghi report.json.
// Chỉ chạy khi có biến môi trường NUSA_SPIKE_OUT (do run-headless.sh đặt).

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Config from 'resource:///org/gnome/shell/misc/config.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {addTimeout, spawnClient, waitForWindow} from './notch.js';

const SETTLE_MS = 700;
const SHOT_HEIGHT = 240;
const FLIP_POLL_MS = 2;
const FLIP_TIMEOUT_MS = 1000;
const RESPAWN_WAIT_MS = 8000;
const PANEL_SLIDE_MS = 250; // cùng cỡ animation-time-autohide của hidetopbar
const CLICK_GAP_US = 30000;
const DEVICE_READY_MS = 300;
const PRESSURE_PUSHES = 20;
const PRESSURE_STEP_PX = 15;
const PRESSURE_GAP_MS = 16;
// Toạ độ trong surface 1100x420 của client (khớp với nook/metrics.py).
const SURFACE_WIDTH = 1100;
const PILL_POINT = {dx: SURFACE_WIDTH / 2, dy: 18};
const TRANSPARENT_POINT = {dx: 40, dy: 100}; // ngoài notch thu gọn, trong notch mở rộng

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');

export class Scenario {
    constructor(session, {outDir, clientPath, log}) {
        this._session = session;
        this._outDir = outDir;
        this._clientPath = clientPath;
        this._log = log;
        this._timeouts = new Set();
        this._signals = [];
        this._plainClients = [];
        this._probes = [];
        this._latency = {};
        this._frames = {painted: 0, notchBelowPanel: 0, actorOutsideLayer: 0};
        GLib.mkdir_with_parents(outDir, 0o755);
    }

    run() {
        this._steps()
            .catch(e => this._log(`scenario failed: ${e.message}\n${e.stack}`))
            .finally(() => {
                this._writeReport();
                this.destroy();
            });
    }

    destroy() {
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this._plainClients.forEach(c => c.get_subprocess()?.force_exit());
        this._plainClients = [];
    }

    async _steps() {
        await this._waitForStartup();
        await this._session.start();
        this._startFrameWatch();
        await this._probe('00-ready');

        const plain = await this._openPlain();
        await this._probe('01-plain-opened');

        plain.make_fullscreen();
        await this._probe('02-plain-fullscreen');
        plain.unmake_fullscreen();
        await this._probe('03-plain-unfullscreen');

        await this._switchWorkspace(1);
        await this._probe('04-workspace-1');
        await this._switchWorkspace(0);
        await this._probe('05-workspace-0');

        Main.overview.show();
        await this._probe('06-overview', {fullScreen: true, extraWaitMs: 1200});
        Main.overview.hide();
        await this._probe('07-overview-closed', {extraWaitMs: 800});

        await this._openPlain();
        await this._probe('08-second-plain');

        this._session.send('expand');
        this._latency.expand = await this._measurePickFlip(TRANSPARENT_POINT, true);
        await this._probe('09-expanded');
        this._session.send('collapse');
        this._latency.collapse = await this._measurePickFlip(TRANSPARENT_POINT, false);
        await this._probe('10-collapsed');

        await this._probePanelDock();

        await this._crashClientAndWaitRespawn();
        await this._probe('11-after-client-crash');

        await this._probeTeardown();
    }

    // Mô phỏng hidetopbar: gắn lại panelBox (removeChrome + addChrome đưa nó lên đỉnh uiGroup), trượt
    // thanh lên/xuống bằng panelBox.y, rồi click thật bằng con trỏ ảo vào notch đã dịch theo thanh.
    async _probePanelDock() {
        const {layoutManager} = Main;
        const panelBox = layoutManager.panelBox;
        layoutManager.removeChrome(panelBox);
        layoutManager.addChrome(panelBox, {affectsStruts: true, trackFullscreen: true});
        await this._probe('12-panel-readded');

        await this._slidePanel(-panelBox.height);
        panelBox.hide();
        await this._probe('13-panel-hidden');

        // Như người dùng thật: đưa chuột lên mép trên và đẩy vào barrier của hidetopbar. Nếu không có
        // hidetopbar (hoặc barrier không chạy trong headless) thì tự trượt thanh xuống như hidetopbar làm.
        const pointer = await this._createPointer();
        const [pillX] = this._pillCenter();
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), pillX, 1);
        for (let i = 0; i < PRESSURE_PUSHES; i++) {
            pointer.notify_relative_motion(GLib.get_monotonic_time(), 0, -PRESSURE_STEP_PX);
            await this._sleep(PRESSURE_GAP_MS);
        }
        await this._sleep(PANEL_SLIDE_MS * 2);
        this._latency.panelRevealedBy = panelBox.visible && panelBox.y === 0 ? 'pointer-pressure' : 'manual-slide';
        if (this._latency.panelRevealedBy === 'manual-slide') {
            panelBox.show();
            await this._slidePanel(0);
        }
        await this._probe('14-panel-shown');

        this._latency.dockedClick = await this._clickPillAndMeasure(pointer);
        await this._probe('15-docked-expanded-by-click');
        this._session.send('collapse');
        await this._measurePickFlip(TRANSPARENT_POINT, false);
        await this._probe('16-docked-collapsed');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), pillX, Main.layoutManager.primaryMonitor.height / 2);
    }

    _slidePanel(y) {
        return new Promise(resolve => {
            Main.layoutManager.panelBox.ease({
                y,
                duration: PANEL_SLIDE_MS,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onComplete: () => resolve(),
            });
        });
    }

    async _createPointer() {
        const seat = Clutter.get_default_backend().get_default_seat();
        const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        // Thiết bị ảo được thêm bất đồng bộ trên luồng input: sự kiện gửi ngay sau khi tạo có thể bị rơi.
        await this._sleep(DEVICE_READY_MS);
        return pointer;
    }

    // Click qua đường input thật (thiết bị ảo → Mutter → Wayland → client) vào tâm viên notch đang hiện,
    // ở vị trí đã dịch theo thanh. Client đổi sang expanded thì input region nở ra, nên đo bằng pick.
    async _clickPillAndMeasure(pointer) {
        const [x, y] = this._pillCenter();
        const now = () => GLib.get_monotonic_time();
        pointer.notify_absolute_motion(now(), x, y);
        await this._sleep(CLICK_GAP_US / 1000);
        const modeAtClick = this._session.dock.mode;
        pointer.notify_button(now(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        await this._sleep(CLICK_GAP_US / 1000);
        pointer.notify_button(now(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
        const result = await this._measurePickFlip(TRANSPARENT_POINT, true);
        return {...result, clickAt: [Math.round(x), Math.round(y)], modeAtClick};
    }

    _pillCenter() {
        const rect = this._session.window.get_frame_rect();
        const layer = this._session.layer;
        const height = this._session.dock.size?.height ?? PILL_POINT.dy * 2;
        return [rect.x + PILL_POINT.dx + layer.translation_x, rect.y + layer.translation_y + height / 2];
    }

    async _crashClientAndWaitRespawn() {
        const oldWindow = this._session.window;
        this._session.client.get_subprocess().force_exit();
        for (let waited = 0; waited < RESPAWN_WAIT_MS; waited += SETTLE_MS) {
            await this._sleep(SETTLE_MS);
            if (this._session.window && this._session.window !== oldWindow)
                return;
        }
        throw new Error('notch client did not respawn');
    }

    // Tắt notch như khi disable extension, kiểm tra layer bị gỡ khỏi uiGroup và không còn cửa sổ notch.
    async _probeTeardown() {
        const layer = this._session.layer;
        const notch = this._session.window;
        this._session.destroy();
        await this._sleep(SETTLE_MS * 2);
        const remaining = global.display.list_all_windows().filter(w => w === notch);
        this._teardown = {
            layerStillInUiGroup: Main.layoutManager.uiGroup.get_children().includes(layer),
            notchWindowStillManaged: remaining.length > 0,
        };
        this._log(`teardown ${JSON.stringify(this._teardown)}`);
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

    async _openPlain() {
        const {client} = spawnClient(this._clientPath, ['--plain']);
        this._plainClients.push(client);
        const win = await waitForWindow(client, this._timeouts);
        Main.activateWindow(win);
        return win;
    }

    async _switchWorkspace(index) {
        const manager = global.workspace_manager;
        const time = global.get_current_time();
        const ws = manager.get_workspace_by_index(index) ?? manager.append_new_workspace(false, time);
        ws.activate(time);
        await this._sleep(SETTLE_MS);
    }

    // ---------- đo ----------

    _startFrameWatch() {
        const id = global.stage.connect('before-paint', () => {
            this._frames.painted++;
            const actor = this._session.window?.get_compositor_private();
            if (actor && actor.get_parent() !== this._session.layer)
                this._frames.actorOutsideLayer++;
            if (!this._isLayerAbovePanel())
                this._frames.notchBelowPanel++;
        });
        this._signals.push([global.stage, id]);
    }

    _isLayerAbovePanel() {
        const {uiGroup, panelBox} = Main.layoutManager;
        const children = uiGroup.get_children();
        return children.indexOf(this._session.layer) > children.indexOf(panelBox);
    }

    _pickAt({dx, dy}) {
        const rect = this._session.window?.get_frame_rect();
        if (!rect)
            return 'no-window';
        const picked = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, rect.x + dx, rect.y + dy);
        if (!picked)
            return 'none';
        if (this._session.layer.contains(picked))
            return 'notch';
        const name = picked.get_name?.() || picked.constructor.name;
        return Main.layoutManager.panelBox.contains(picked) ? `panel:${name}` : name;
    }

    _measurePickFlip(point, expectNotch) {
        const startUs = GLib.get_monotonic_time();
        const startFrames = this._frames.painted;
        return new Promise(resolve => {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, FLIP_POLL_MS, () => {
                const isNotch = this._pickAt(point) === 'notch';
                const elapsedMs = (GLib.get_monotonic_time() - startUs) / 1000;
                if (isNotch === expectNotch || elapsedMs > FLIP_TIMEOUT_MS) {
                    this._timeouts.delete(id);
                    resolve({
                        ok: isNotch === expectNotch,
                        ms: Math.round(elapsedMs * 10) / 10,
                        frames: this._frames.painted - startFrames,
                    });
                    return GLib.SOURCE_REMOVE;
                }
                return GLib.SOURCE_CONTINUE;
            });
            this._timeouts.add(id);
        });
    }

    async _probe(label, {fullScreen = false, extraWaitMs = 0} = {}) {
        await this._sleep(SETTLE_MS + extraWaitMs);
        const win = this._session.window;
        const actor = win?.get_compositor_private();
        const rect = win?.get_frame_rect();
        const record = {
            label,
            frameRect: rect ? {x: rect.x, y: rect.y, w: rect.width, h: rect.height} : null,
            skipTaskbar: win?.skip_taskbar,
            onAllWorkspaces: win?.is_on_all_workspaces(),
            actorInLayer: actor?.get_parent() === this._session.layer,
            layerAbovePanel: this._isLayerAbovePanel(),
            layerVisible: this._session.layer.visible,
            dockMode: this._session.dock?.mode ?? null,
            layerTranslation: [this._session.layer.translation_x, this._session.layer.translation_y],
            panelY: Main.layoutManager.panelBox.y,
            hideReasons: this._session.hideReasons,
            panelVisible: Main.layoutManager.panelBox.visible,
            pickPill: this._pickAt(PILL_POINT),
            pickTransparent: this._pickAt(TRANSPARENT_POINT),
            overviewVisible: Main.overview.visible,
            activeWorkspace: global.workspace_manager.get_active_workspace_index(),
            frames: {...this._frames},
        };
        const height = fullScreen ? Main.layoutManager.primaryMonitor.height : SHOT_HEIGHT;
        record.screenshot = await this._shoot(label, height);
        this._probes.push(record);
        this._log(JSON.stringify(record));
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

    _writeReport() {
        const monitor = Main.layoutManager.primaryMonitor;
        const report = {
            shellVersion: Config.PACKAGE_VERSION,
            monitor: {x: monitor.x, y: monitor.y, width: monitor.width, height: monitor.height},
            panelHeight: Main.layoutManager.panelBox.height,
            inputRegionLatency: this._latency,
            teardown: this._teardown ?? null,
            probes: this._probes,
        };
        const path = GLib.build_filenamev([this._outDir, 'report.json']);
        GLib.file_set_contents(path, JSON.stringify(report, null, 2));
        this._log(`report written: ${path}`);
    }

    _sleep(ms) {
        return new Promise(resolve => addTimeout(this._timeouts, ms, resolve));
    }
}
