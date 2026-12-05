// Kịch bản headless Mốc 1 (T4 + T5). Chỉ chạy khi có NUSA_TEST_OUT (tests/headless/run.sh đặt).
// Điều khiển extension sản phẩm từ bên ngoài, đo bằng pick của Clutter và con trỏ ảo, ghi report.json.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Config from 'resource:///org/gnome/shell/misc/config.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {glassSteps} from './glassSteps.js';
import {PlainClient} from './plainClient.js';
import {VirtualPointer} from './pointer.js';
import * as P from './probes.js';
import {autohideSteps, edgeSteps} from './revealSteps.js';

const CYCLES = Number(GLib.getenv('NUSA_TEST_CYCLES') ?? 20);
const SETTLE_MS = 700;
const POLL_MS = 5;
const WAIT_MS = 15000;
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
        run = new Run(outDir, this.dir.get_path());
        run.start();
    }

    disable() {
        // Cố ý giữ `run`, xem chú thích ở trên.
    }
}

function isInLayer(layer, win) {
    const actor = win?.get_compositor_private();
    return Boolean(layer && actor && layer.contains(actor));
}

class Run {
    constructor(outDir, harnessDir) {
        this._outDir = outDir;
        this._harnessDir = harnessDir;
        this.outDir = outDir;
        this.harnessDir = harnessDir;
        this._probes = [];
        this._checks = {};
        this._timings = {};
        this._clientPath = GLib.getenv('NUSA_TEST_CLIENT_PATH');
        this.sleep = ms => this._sleep(ms);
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
        await this.waitPinned();
        await this.probe('00-ready');
        const ready = this._probes.at(-1);
        const m = P.monitor();
        this.check('pinnedAtTopCenter', ready.frameRect?.y === 0 &&
            ready.frameRect.x + ready.frameRect.w / 2 === m.x + m.width / 2);
        this.check('dockTypeHiddenFromLists', ready.windowType === 'DOCK' && ready.skipTaskbar && !ready.inTabList);
        this.check('onAllWorkspaces', ready.onAllWorkspaces);
        this.check('actorInLayerAbovePanel', ready.actorInLayer && ready.layerAbovePanel);
        this.check('idleIsHiddenAndClickThrough', ready.pick.pill !== 'notch' && ready.pick.body !== 'notch' &&
            !ready.session.reveal.revealed);
        this.check('clockMovedRight', ready.clock === 'right');

        this.pointer = await VirtualPointer.create(this.sleep);
        const steps = ready.session.isAutohidePanel ? autohideSteps : edgeSteps;
        this._timings.revealMode = ready.session.isAutohidePanel ? 'hidetopbar' : 'edge-barrier';
        await steps(this);
        await this._tabbarSteps();
        await glassSteps(this);

        await this._overviewAndFullscreen();
        await this._panelReadd();
        await this._crashAndWaitRespawn();
        await this.probe('09-after-crash');
        this.check('respawnPinned', this._probes.at(-1).actorInLayer && this._probes.at(-1).frameRect?.y === 0);

        await this._cycleEnableDisable();
        this._checks.scenarioCompleted = true;
    }

    // ---------- các bước chung ----------

    async _tabbarSteps() {
        const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
        const send = msg => {
            if (!P.session()?.notchClient?.send(msg))
                throw new Error(`could not send ${msg.t}`);
        };
        this.moveAway();
        send({t: 'reveal', on: true, reason: 'key'});
        await this.sleep(450);
        send({t: 'open', reason: 'key'});
        await this.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home for tabbar', 2000);
        await this.sleep(500);

        const barWidth = hasDemo ? 242 + 26.5 : 242;
        const barLeft = 550 - barWidth / 2;
        const barRight = 550 + barWidth / 2;
        const y = 146 + 10 + 13;
        this.check('tabbarClickRegionMatchesWidth',
            P.pickAt({dx: barLeft + 2, dy: y}) === 'notch' &&
            P.pickAt({dx: barRight - 2, dy: y}) === 'notch' &&
            P.pickAt({dx: barLeft - 3, dy: y}) !== 'notch' &&
            P.pickAt({dx: barRight + 3, dy: y}) !== 'notch');

        const musicX = barLeft + 5 + 73 + 26.5 / 2;
        await this.pointer.click(P.screenPoint({dx: musicX, dy: y}));
        await this.sleep(250);
        this.check('dimmedTabDoesNotSwitch', P.session().debugState.state.view === 'home');

        if (hasDemo) {
            const demoX = barLeft + 5 + 73 + 6 * 26.5 + 26.5 / 2;
            await this.pointer.click(P.screenPoint({dx: demoX, dy: y}));
            await this.waitFor(() => P.session()?.debugState?.state?.view === 'demo', 'demo tab switch', 2000);
            await this.probe('03b-tab-demo');
            this.check('demoTabSwitchesView', P.session().debugState.state.view === 'demo');

            const homeX = barLeft + 5 + 26.5 / 2;
            const demoY = 220 + 10 + 13;
            await this.pointer.click(P.screenPoint({dx: homeX, dy: demoY}));
            await this.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'home tab switch back', 2000);
            this.check('homeTabSwitchesBack', P.session().debugState.state.view === 'home');
        }

        send({t: 'close', reason: 'key'});
        this.moveAway();
        await this.sleep(500);
        send({t: 'reveal', on: false, reason: 'key'});
        await this.sleep(500);
    }

    async _overviewAndFullscreen() {
        await this.revealByPointer();
        this.moveAway();
        Main.overview.show();
        await this.probe('06-overview', {extraWaitMs: 1200});
        const inOverview = this._probes.at(-1);
        this.check('overviewHidesNotch', !inOverview.layerVisible && !inOverview.session.reveal.revealed);
        Main.overview.hide();
        await this.probe('07-overview-closed', {extraWaitMs: 800});
        const after = this._probes.at(-1);
        this.check('overviewClosedStaysHidden', after.layerVisible && after.pick.pill !== 'notch');

        const plain = new PlainClient(GLib.build_filenamev([this._harnessDir, 'plainWindow.py']));
        try {
            await this.waitFor(() => plain.isShown(), 'plain window');
            plain.window.make_fullscreen();
            await this.waitFor(() => !P.layerActor().visible, 'layer hidden by fullscreen', 3000).catch(() => {});
            await this.probe('08-fullscreen');
            this.check('fullscreenHidesNotch', !this._probes.at(-1).layerVisible);
            plain.window.unmake_fullscreen();
            await this.waitFor(() => P.layerActor().visible, 'layer back after fullscreen', 3000).catch(() => {});
            this.check('unfullscreenShowsLayer', P.layerActor().visible);
        } finally {
            plain.destroy();
        }
    }

    async _panelReadd() {
        const {layoutManager} = Main;
        layoutManager.removeChrome(layoutManager.panelBox);
        layoutManager.addChrome(layoutManager.panelBox, {affectsStruts: true, trackFullscreen: true});
        await this.sleep(SETTLE_MS);
        this.check('layerAbovePanelAfterReadd', P.isLayerAbovePanel());
    }

    async _crashAndWaitRespawn() {
        const oldWindow = P.notchWindow();
        GLib.spawn_command_line_sync(`kill -9 ${P.session().notchClient.pid}`);
        const t = GLib.get_monotonic_time();
        await this.waitFor(() => {
            const win = P.notchWindow();
            return win && win !== oldWindow && P.isPinned(win);
        }, 'respawn');
        this._timings.respawnMs = P.msSince(t);
    }

    async _cycleEnableDisable() {
        const disableMs = [];
        const enableMs = [];
        for (let i = 0; i < CYCLES; i++) {
            let t = GLib.get_monotonic_time();
            Main.extensionManager.disableExtension(P.PRODUCT);
            await this.waitFor(() => P.leftovers(this._clientPath).total === 0, 'teardown');
            disableMs.push(P.msSince(t));
            t = GLib.get_monotonic_time();
            Main.extensionManager.enableExtension(P.PRODUCT);
            await this.waitPinned();
            enableMs.push(P.msSince(t));
        }
        const whileEnabled = P.leftovers(this._clientPath);
        Main.extensionManager.disableExtension(P.PRODUCT);
        await this.waitFor(() => P.leftovers(this._clientPath).total === 0, 'final teardown').catch(() => {});
        await this.sleep(SETTLE_MS);
        const afterDisable = P.leftovers(this._clientPath);
        this._timings.cycles = {count: CYCLES, disableMs: P.stats(disableMs), enableMs: P.stats(enableMs)};
        this._timings.leftovers = {whileEnabled, afterDisable};
        this.check('exactlyOneNotchWhileEnabled', whileEnabled.layers === 1 && whileEnabled.slots === 1 &&
            whileEnabled.windows === 1 && whileEnabled.processes === 1);
        this.check('nothingLeftAfterDisable', afterDisable.total === 0);
        this.check('clockRestoredAfterDisable', P.clockBox() === 'center');
        this.check('panelUntranslatedAfterDisable', Main.layoutManager.panelBox.translation_y === 0);
    }

    // ---------- tiện ích cho các bước (dùng cả ở revealSteps.js) ----------

    session() {
        return P.session();
    }

    centerX() {
        const m = P.monitor();
        return m.x + m.width / 2;
    }

    moveAway() {
        const m = P.monitor();
        this.pointer.moveTo(this.centerX(), m.y + m.height * 0.7);
    }

    /** Hiện notch đúng cách người dùng làm: đẩy chuột vào mép trên ở giữa. */
    async revealByPointer() {
        await this.pointer.pushTopEdge(this.centerX(), P.monitor().y);
        return this.waitPick(P.PILL, true, 2500);
    }

    check(name, value) {
        this._checks[name] = Boolean(value);
    }

    timing(name, value) {
        this._timings[name] = value;
    }

    waitPinned() {
        return this.waitFor(() => {
            const win = P.notchWindow();
            return win && P.isPinned(win);
        }, 'pinned notch window');
    }

    /** Chờ pick tại `point` thành (hoặc thôi là) notch. Trả `{ok, ms}`. */
    waitPick(point, expectNotch, timeoutMs = 1500) {
        const startUs = GLib.get_monotonic_time();
        return new Promise(resolve => {
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS, () => {
                const isNotch = P.pickAt(point) === 'notch';
                const ms = P.msSince(startUs);
                if (isNotch !== expectNotch && ms < timeoutMs)
                    return GLib.SOURCE_CONTINUE;
                resolve({ok: isNotch === expectNotch, ms});
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    async probe(label, {extraWaitMs = 0} = {}) {
        await this.sleep(SETTLE_MS + extraWaitMs);
        const win = P.notchWindow();
        const rect = win?.get_frame_rect();
        const layer = P.layerActor();
        const tabList = global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
        const record = {
            label,
            frameRect: rect ? {x: rect.x, y: rect.y, w: rect.width, h: rect.height} : null,
            windowType: win ? Object.keys(Meta.WindowType).find(k => Meta.WindowType[k] === win.get_window_type()) : null,
            skipTaskbar: win?.skip_taskbar ?? null,
            inTabList: win ? tabList.includes(win) : null,
            onAllWorkspaces: win?.is_on_all_workspaces() ?? null,
            actorInLayer: isInLayer(layer, win),
            layerAbovePanel: P.isLayerAbovePanel(),
            layerVisible: layer?.visible ?? null,
            layerTranslation: layer ? [layer.translation_x, layer.translation_y] : null,
            pick: {pill: P.pickAt(P.PILL), body: P.pickAt(P.BODY), outside: P.pickAt(P.OUTSIDE)},
            clock: P.clockBox(),
            session: P.session()?.debugState ?? null,
            lastGlass: P.session()?.lastGlass ?? null,
        };
        record.screenshot = await this._shoot(label);
        this._probes.push(record);
        console.log(`[nusa-test] ${JSON.stringify(record)}`);
        return record;
    }

    waitFor(predicate, what, timeoutMs = WAIT_MS) {
        const startUs = GLib.get_monotonic_time();
        return new Promise((resolve, reject) => {
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS * 4, () => {
                if (predicate()) {
                    resolve();
                    return GLib.SOURCE_REMOVE;
                }
                if (P.msSince(startUs) > timeoutMs) {
                    reject(new Error(`timed out waiting for ${what}`));
                    return GLib.SOURCE_REMOVE;
                }
                return GLib.SOURCE_CONTINUE;
            });
        });
    }

    _sleep(ms) {
        return new Promise(resolve => {
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
                resolve();
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    async _shoot(label) {
        const m = P.monitor();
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
        await this.sleep(SETTLE_MS);
    }

    _diagnose() {
        return {
            session: P.session()?.debugState ?? null,
            adopted: Boolean(P.notchWindow()),
            windows: global.display.list_all_windows().map(w => {
                const r = w.get_frame_rect();
                return {title: w.get_title(), rect: [r.x, r.y, r.width, r.height],
                    parent: w.get_compositor_private()?.get_parent()?.get_name() ?? null};
            }),
        };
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
