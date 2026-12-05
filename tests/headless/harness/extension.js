// Kịch bản headless cho Mốc 1 / T4. Chỉ chạy khi có NUSA_TEST_OUT (tests/headless/run.sh đặt).
// Điều khiển extension sản phẩm từ bên ngoài, đo bằng pick của Clutter và con trỏ ảo, ghi report.json.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Config from 'resource:///org/gnome/shell/misc/config.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const PRODUCT = 'nusa-island@nhatnam201104.github.io';
const LAYER_NAME = 'nusaNotchLayer';
const WINDOW_TITLE = 'nusa-island-notch';
const CYCLES = Number(GLib.getenv('NUSA_TEST_CYCLES') ?? 20);
// Toạ độ trong surface 1100×420 của client (crates/nusa-island/src/metrics.rs).
const PILL = {dx: 550, dy: 17}; // giữa notch thu gọn 232×34
const BODY = {dx: 550, dy: 100}; // trong panel home 1050×146, ngoài notch thu gọn
const OUTSIDE = {dx: 40, dy: 300}; // trong suốt ở mọi trạng thái
const SETTLE_MS = 700;
const POLL_MS = 5;
const WAIT_MS = 15000;
const DEVICE_READY_MS = 300;
const CLICK_GAP_MS = 30;
const SHOT_HEIGHT = 260;

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');

// Một lần chạy cho cả phiên shell. gnome-shell tạm tắt rồi bật lại mọi extension bật sau extension
// bị tắt (_callExtensionDisable), và thứ tự bật lúc khởi động theo thứ tự nạp thư mục, nên harness
// có thể bị tắt/bật lại giữa vòng tắt/bật extension sản phẩm. Kịch bản phải sống qua việc đó:
// disable() không huỷ nó. Chỉ chấp nhận được vì harness chỉ chạy trong shell headless dùng một lần.
let run = null;

export default class HarnessExtension extends Extension {
    enable() {
        const outDir = GLib.getenv('NUSA_TEST_OUT');
        if (!outDir || run)
            return;
        run = new Run(outDir);
        run.start();
    }

    disable() {
        // Cố ý giữ `run`, xem chú thích ở trên.
    }
}

class Run {
    constructor(outDir) {
        this._outDir = outDir;
        this._probes = [];
        this._checks = {};
        this._timings = {};
        this._clientPath = GLib.getenv('NUSA_TEST_CLIENT_PATH');
        GLib.mkdir_with_parents(outDir, 0o755);
    }

    start() {
        this._steps()
            .catch(e => {
                this._checks.scenarioCompleted = false;
                console.error(`[nusa-test] scenario failed: ${e.message}\n${e.stack}`);
                console.error(`[nusa-test] state at failure: ${JSON.stringify(this._diagnose())}`);
            })
            .finally(() => this._writeReport());
    }

    async _steps() {
        await this._waitForStartup();
        await this._waitPinned();
        await this._probe('00-ready');
        const ready = this._probes.at(-1);
        this._check('pinnedAtTopCenter', ready.frameRect?.y === 0 &&
            ready.frameRect.x + ready.frameRect.w / 2 === this._monitor().x + this._monitor().width / 2);
        this._check('dockTypeHiddenFromLists', ready.windowType === 'DOCK' && ready.skipTaskbar && !ready.inTabList);
        this._check('onAllWorkspaces', ready.onAllWorkspaces);
        this._check('actorInLayerAbovePanel', ready.actorInLayer && ready.layerAbovePanel);
        this._check('idleIsClickThrough', ready.pick.pill !== 'notch' && ready.pick.body !== 'notch');

        this._send({t: 'reveal', on: true, reason: 'edge'});
        this._timings.reveal = await this._waitPick(PILL, true);
        await this._probe('01-revealed');
        this._check('revealedPillTakesClicks', this._timings.reveal.ok);
        this._check('aroundCollapsedIsClickThrough', this._probes.at(-1).pick.body !== 'notch');

        const pointer = await this._createPointer();
        await this._click(pointer, PILL);
        this._timings.clickExpand = await this._waitPick(BODY, true);
        await this._probe('02-expanded-by-click');
        this._check('clickExpands', this._timings.clickExpand.ok);
        this._check('outsideStaysClickThrough', this._probes.at(-1).pick.outside !== 'notch');

        this._movePointer(pointer, this._monitor().width / 2, this._monitor().height * 0.7);
        this._timings.leaveCollapse = await this._waitPick(BODY, false, 2000);
        await this._probe('03-collapsed-after-leave');
        this._check('leaveCollapses', this._timings.leaveCollapse.ok);

        this._send({t: 'reveal', on: false, reason: 'edge'});
        this._timings.conceal = await this._waitPick(PILL, false);
        await this._probe('04-hidden');
        this._check('concealHides', this._timings.conceal.ok);

        const {layoutManager} = Main;
        layoutManager.removeChrome(layoutManager.panelBox);
        layoutManager.addChrome(layoutManager.panelBox, {affectsStruts: true, trackFullscreen: true});
        await this._probe('05-panel-readded');
        this._check('layerAbovePanelAfterReadd', this._probes.at(-1).layerAbovePanel);

        await this._crashAndWaitRespawn();
        await this._probe('06-after-crash');
        this._check('respawnPinned', this._probes.at(-1).actorInLayer && this._probes.at(-1).frameRect?.y === 0);

        await this._cycleEnableDisable();
        this._checks.scenarioCompleted = true;
    }

    // ---------- bật/tắt ----------

    async _cycleEnableDisable() {
        const disableMs = [];
        const enableMs = [];
        for (let i = 0; i < CYCLES; i++) {
            let t = GLib.get_monotonic_time();
            Main.extensionManager.disableExtension(PRODUCT);
            await this._waitFor(() => this._leftovers().total === 0, 'teardown');
            disableMs.push(msSince(t));
            t = GLib.get_monotonic_time();
            Main.extensionManager.enableExtension(PRODUCT);
            await this._waitPinned();
            enableMs.push(msSince(t));
        }
        const whileEnabled = this._leftovers();
        Main.extensionManager.disableExtension(PRODUCT);
        await this._waitFor(() => this._leftovers().total === 0, 'final teardown').catch(() => {});
        await this._sleep(SETTLE_MS);
        const afterDisable = this._leftovers();
        this._timings.cycles = {count: CYCLES, disableMs: stats(disableMs), enableMs: stats(enableMs)};
        this._timings.leftovers = {whileEnabled, afterDisable};
        this._check('exactlyOneNotchWhileEnabled',
            whileEnabled.layers === 1 && whileEnabled.windows === 1 && whileEnabled.processes === 1);
        this._check('nothingLeftAfterDisable', afterDisable.total === 0);
    }

    _leftovers() {
        const layers = Main.layoutManager.uiGroup.get_children().filter(a => a.get_name() === LAYER_NAME).length;
        const windows = global.display.list_all_windows().filter(w => w.get_title() === WINDOW_TITLE).length;
        const processes = countProcesses(this._clientPath);
        return {layers, windows, processes, total: layers + windows + processes};
    }

    async _crashAndWaitRespawn() {
        const ext = this._product();
        const oldWindow = ext.notchLayer.window;
        const pid = ext.notchClient.pid;
        GLib.spawn_command_line_sync(`kill -9 ${pid}`);
        const t = GLib.get_monotonic_time();
        await this._waitFor(() => {
            const win = this._product()?.notchLayer?.window;
            return win && win !== oldWindow && this._isPinned(win);
        }, 'respawn');
        this._timings.respawnMs = msSince(t);
    }

    _diagnose() {
        const layer = this._product()?.notchLayer;
        return {
            hasProduct: Boolean(this._product()),
            adopted: Boolean(layer?.window),
            layerChildren: layer?.actor.get_n_children() ?? null,
            windows: global.display.list_all_windows().map(w => {
                const r = w.get_frame_rect();
                return {title: w.get_title(), type: w.get_window_type(), rect: [r.x, r.y, r.width, r.height],
                    sticky: w.is_on_all_workspaces(), skip: w.skip_taskbar,
                    parent: w.get_compositor_private()?.get_parent()?.get_name() ?? null};
            }),
        };
    }

    // ---------- con trỏ ảo ----------

    async _createPointer() {
        const seat = Clutter.get_default_backend().get_default_seat();
        const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        // Thiết bị ảo được thêm bất đồng bộ: sự kiện gửi ngay sau khi tạo có thể bị rơi (bẫy 9).
        await this._sleep(DEVICE_READY_MS);
        return pointer;
    }

    _movePointer(pointer, x, y) {
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
    }

    async _click(pointer, {dx, dy}) {
        const rect = this._window().get_frame_rect();
        this._movePointer(pointer, rect.x + dx, rect.y + dy);
        await this._sleep(CLICK_GAP_MS);
        pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        await this._sleep(CLICK_GAP_MS);
        pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
    }

    // ---------- đo ----------

    _product() {
        return Main.extensionManager.lookup(PRODUCT)?.stateObj ?? null;
    }

    _window() {
        return this._product()?.notchLayer?.window ?? null;
    }

    _send(msg) {
        if (!this._product()?.notchClient?.send(msg))
            throw new Error(`could not send ${msg.t}`);
    }

    _monitor() {
        return Main.layoutManager.primaryMonitor;
    }

    _isPinned(win) {
        return win.get_frame_rect().y === this._monitor().y && win.is_on_all_workspaces() && win.skip_taskbar;
    }

    _waitPinned() {
        return this._waitFor(() => {
            const win = this._window();
            return win && this._isPinned(win);
        }, 'pinned notch window');
    }

    _isLayerAbovePanel() {
        const {uiGroup, panelBox} = Main.layoutManager;
        const children = uiGroup.get_children();
        const layer = this._product()?.notchLayer?.actor;
        return Boolean(layer) && children.indexOf(layer) > children.indexOf(panelBox);
    }

    _pickAt({dx, dy}) {
        const rect = this._window()?.get_frame_rect();
        if (!rect)
            return 'no-window';
        const picked = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, rect.x + dx, rect.y + dy);
        if (!picked)
            return 'none';
        if (this._product()?.notchLayer?.actor.contains(picked))
            return 'notch';
        return Main.layoutManager.panelBox.contains(picked) ? 'panel' : picked.constructor.name;
    }

    _waitPick(point, expectNotch, timeoutMs = 1500) {
        const startUs = GLib.get_monotonic_time();
        return new Promise(resolve => {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS, () => {
                const isNotch = this._pickAt(point) === 'notch';
                const ms = msSince(startUs);
                if (isNotch !== expectNotch && ms < timeoutMs)
                    return GLib.SOURCE_CONTINUE;
                resolve({ok: isNotch === expectNotch, ms});
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    async _probe(label) {
        await this._sleep(SETTLE_MS);
        const win = this._window();
        const rect = win?.get_frame_rect();
        const tabList = global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
        const record = {
            label,
            frameRect: rect ? {x: rect.x, y: rect.y, w: rect.width, h: rect.height} : null,
            windowType: win ? Object.keys(Meta.WindowType).find(k => Meta.WindowType[k] === win.get_window_type()) : null,
            skipTaskbar: win?.skip_taskbar ?? null,
            inTabList: win ? tabList.includes(win) : null,
            onAllWorkspaces: win?.is_on_all_workspaces() ?? null,
            actorInLayer: win?.get_compositor_private()?.get_parent() === this._product()?.notchLayer?.actor,
            layerAbovePanel: this._isLayerAbovePanel(),
            pick: {pill: this._pickAt(PILL), body: this._pickAt(BODY), outside: this._pickAt(OUTSIDE)},
            lastGlass: this._product()?.lastGlass ?? null,
        };
        record.screenshot = await this._shoot(label);
        this._probes.push(record);
        console.log(`[nusa-test] ${JSON.stringify(record)}`);
    }

    async _shoot(label) {
        const m = this._monitor();
        const path = GLib.build_filenamev([this._outDir, `${label}.png`]);
        try {
            const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot_area(m.x, m.y, m.width, SHOT_HEIGHT, stream);
            stream.close(null);
            return path;
        } catch (e) {
            console.warn(`[nusa-test] screenshot ${label} failed: ${e.message}`);
            return null;
        }
    }

    _check(name, value) {
        this._checks[name] = Boolean(value);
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

    _waitFor(predicate, what, timeoutMs = WAIT_MS) {
        const startUs = GLib.get_monotonic_time();
        return new Promise((resolve, reject) => {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS * 4, () => {
                if (predicate()) {
                    resolve();
                    return GLib.SOURCE_REMOVE;
                }
                if (msSince(startUs) > timeoutMs) {
                    reject(new Error(`timed out waiting for ${what}`));
                    return GLib.SOURCE_REMOVE;
                }
                return GLib.SOURCE_CONTINUE;
            });
        });
    }

    _sleep(ms) {
        return new Promise(resolve => {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
                resolve();
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    _writeReport() {
        const report = {
            shellVersion: Config.PACKAGE_VERSION,
            checks: this._checks,
            passed: Object.values(this._checks).every(Boolean) && this._checks.scenarioCompleted === true,
            timings: this._timings,
            probes: this._probes,
        };
        const path = GLib.build_filenamev([this._outDir, 'report.json']);
        GLib.file_set_contents(path, JSON.stringify(report, null, 2));
        console.log(`[nusa-test] report written: ${path} passed=${report.passed}`);
    }
}

function msSince(startUs) {
    return Math.round((GLib.get_monotonic_time() - startUs) / 100) / 10;
}

function stats(values) {
    const sorted = [...values].sort((a, b) => a - b);
    return {min: sorted[0], median: sorted[Math.floor(sorted.length / 2)], max: sorted.at(-1)};
}

// Đếm tiến trình notch còn sống (đọc /proc/*/cmdline, không gọi pgrep để không phụ thuộc procps).
function countProcesses(clientPath) {
    if (!clientPath)
        return 0;
    const proc = Gio.File.new_for_path('/proc');
    const children = proc.enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
    let count = 0;
    let info;
    while ((info = children.next_file(null))) {
        const name = info.get_name();
        if (!/^\d+$/.test(name))
            continue;
        try {
            const [, bytes] = GLib.file_get_contents(`/proc/${name}/cmdline`);
            const argv0 = new TextDecoder().decode(bytes).split('\0')[0];
            if (argv0 === clientPath && isAlive(name))
                count++;
        } catch {
            // Tiến trình vừa thoát giữa chừng.
        }
    }
    children.close(null);
    return count;
}

// Zombie chưa được reap vẫn có cmdline rỗng; kiểm thêm trạng thái cho chắc.
function isAlive(pid) {
    const [, bytes] = GLib.file_get_contents(`/proc/${pid}/stat`);
    const state = new TextDecoder().decode(bytes).split(') ')[1]?.[0];
    return state !== 'Z' && state !== 'X';
}
