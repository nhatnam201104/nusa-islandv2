// Một phiên notch: tiến trình Rust + layer ghim + đồng hồ + ghép thanh + ẩn/hiện (Mốc 1, T4–T5).
// Mọi thành phần được tạo trong constructor và gỡ theo thứ tự ngược lại trong destroy().

import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {ClientProcess} from './clientProcess.js';
import {EdgeBarrier} from './edgeBarrier.js';
import {createFeatureRouter} from './featureRouter.js';
import {FEATURES} from './features/index.js';
import {GlassLayer} from './glass.js';
import {NotchLayer} from './notchLayer.js';
import {PanelClock} from './panelClock.js';
import {PanelDock} from './panelDock.js';
import {PanelSync} from './panelSync.js';
import {RevealController} from './revealController.js';
import {isInTopCenterStrip, isPointInRect} from './revealPolicy.js';
import {Visibility} from './visibility.js';

const HIDETOPBAR_UUID = 'hidetopbar@mathieu.bidon.ca';
// Bằng bề ngang notch thu gọn (COLLAPSED trong crates/nusa-island/src/metrics.rs, 232 pt @ 1,25×).
const EDGE_BARRIER_WIDTH = 290;
const HIDDEN_TOP_STRIP_HEIGHT = 4;
const BUTTON_MASK = Clutter.ModifierType.BUTTON1_MASK |
    Clutter.ModifierType.BUTTON2_MASK |
    Clutter.ModifierType.BUTTON3_MASK;

export class NotchSession {
    /**
     * @param {object} params
     * @param {string} params.clientPath binary đã kiểm là chạy được
     * @param {{pressureThreshold: number, pressureTimeoutMs: number, hideDelayMs: number,
     *          cooldownMs: number, glass: boolean}} params.config
     * @param {object|null} [params.settings]
     * @param {object} params.log
     */
    constructor({clientPath, config, settings = null, log}) {
        this._config = {...config};
        this._settings = settings;
        this._log = log;
        this._lastGlass = null;
        this._clientState = {expanded: false, view: 'hidden'};
        this._edgeBarrier = null;
        this._hiddenHoverWatch = null;
        this._isAutohidePanel = false;
        this._lastClientHomeSlots = null;
        this._panelSignals = [];
        this._stageKeyCaptureId = 0;
        this._homeSlotsChangedId = settings
            ? settings.connect('changed::home-slots', () => this._sendHomeSlots())
            : 0;

        this._layer = new NotchLayer({log});
        this._glass = new GlassLayer();
        this._glass.setEnabled(config.glass);
        this._layer.addUnderlay(this._glass.actor);
        this._client = new ClientProcess({
            path: clientPath,
            getMonitor: primaryMonitorInfo,
            onWindow: (win, client) => {
                this._layer.adopt(win, client);
                this._glass.setWindowActor(win.get_compositor_private());
            },
            onWindowGone: () => {
                this._glass.setWindowActor(null);
                this._layer.forget();
            },
            onMessage: msg => this._onMessage(msg),
            log,
        });
        this._visibility = new Visibility({onChange: visible => this._onVisibleChanged(visible)});
        this._layer.setShown(this._visibility.visible);
        this._panelSync = new PanelSync({
            onHoldChange: () => this._reveal.panel(this._isPanelShown()),
            log,
        });
        this._reveal = new RevealController({
            config,
            send: msg => this._client.send(msg),
            visible: this._visibility.visible,
            onStateChange: () => this._syncPanelHold(),
        });
        this._clock = new PanelClock({log});
        this._dock = new PanelDock({
            layer: this._layer.actor,
            onChange: size => this._onDockChanged(size),
            log,
        });
        this._extensionStateId = Main.extensionManager.connect('extension-state-changed', (_m, ext) => {
            if (ext.uuid === HIDETOPBAR_UUID)
                this._syncAutohidePanel();
        });
        this._attachTopHover();
        this._features = createFeatureRouter(FEATURES, {
            send: msg => this._client.send(msg),
            log,
            settings,
        });
        this._syncAutohidePanel();
        this._client.start();
    }

    get notchClient() {
        return this._client;
    }

    get notchLayer() {
        return this._layer;
    }

    get lastGlass() {
        return this._lastGlass;
    }

    get glassActor() {
        return this._glass.actor;
    }

    setGlassEnabled(isEnabled) {
        this._glass.setEnabled(isEnabled);
    }

    updateConfig(partial) {
        this._config = {...this._config, ...partial};
        this._reveal.updateConfig(partial);
    }

    /** Trả instance của một feature phía extension theo tiền tố (cho Mốc 5 và headless). */
    feature(prefix) {
        return this._features.get(prefix);
    }

    /** Cho kịch bản headless: trạng thái ẩn/hiện, màn đang mở, viên nang đang ghép, có rào riêng không. */
    get debugState() {
        return {
            reveal: this._reveal.state,
            state: this._clientState,
            dock: this._dock.size,
            visible: this._visibility.visible,
            hasEdgeBarrier: this._edgeBarrier !== null,
            isAutohidePanel: this._isAutohidePanel,
        };
    }

    destroy() {
        this._disconnectStageKeyCapture();
        this._features.destroy();
        this._disconnectHiddenTopHoverWatch();
        this._panelSignals.forEach(([obj, id]) => obj.disconnect(id));
        this._panelSignals = [];
        if (this._homeSlotsChangedId && this._settings)
            this._settings.disconnect(this._homeSlotsChangedId);
        this._homeSlotsChangedId = 0;
        this._settings = null;
        Main.extensionManager.disconnect(this._extensionStateId);
        this._edgeBarrier?.destroy();
        this._edgeBarrier = null;
        this._panelSync?.destroy();
        this._panelSync = null;
        this._reveal.destroy();
        this._visibility.destroy();
        this._dock.destroy();
        this._clock.destroy();
        this._glass.destroy();
        // Thứ tự bắt buộc: ẩn layer (unmap) trước khi kill tiến trình.
        this._layer.destroy();
        this._client.destroy();
        this._lastGlass = null;
    }

    // Có hidetopbar thì dùng rào của nó: thanh trượt xuống là tín hiệu hiện (quyết định 10a, S14).
    // Theo dõi mép trên qua CursorTracker chỉ khi thanh đang ẩn; không có hidetopbar thì dựng rào riêng.
    _syncAutohidePanel() {
        const ext = Main.extensionManager.lookup(HIDETOPBAR_UUID);
        this._isAutohidePanel = ext?.state === ExtensionState.ACTIVE;
        this._dock.setUnifiedAutohide(this._isAutohidePanel);
        if (this._isAutohidePanel) {
            this._edgeBarrier?.destroy();
            this._edgeBarrier = null;
        } else {
            this._disconnectHiddenTopHoverWatch();
            if (!this._edgeBarrier) {
                this._edgeBarrier = new EdgeBarrier({
                    width: EDGE_BARRIER_WIDTH,
                    threshold: this._config.pressureThreshold,
                    timeoutMs: this._config.pressureTimeoutMs,
                    onTrigger: () => this._reveal.edge(),
                });
            }
        }
        this._reveal.panel(this._isPanelShown());
        this._syncPanelHold();
    }

    _isPanelShown() {
        return this._isAutohidePanel && this._dock.isPanelRevealed && !this._panelSync.isSelfHeld;
    }

    _syncPanelHold() {
        this._panelSync?.sync({
            enabled: this._isAutohidePanel,
            visible: this._visibility.visible,
            reveal: this._reveal.state,
        });
        this._syncHiddenTopHoverWatch();
    }

    _syncHiddenTopHoverWatch() {
        const shouldWatch = Boolean(
            this._isAutohidePanel &&
            !this._dock.isPanelRevealed &&
            this._visibility.visible
        );
        if (!shouldWatch) {
            this._disconnectHiddenTopHoverWatch();
            return;
        }
        if (this._hiddenHoverWatch)
            return;
        const tracker = typeof global.backend?.get_cursor_tracker === 'function'
            ? global.backend.get_cursor_tracker()
            : Meta.CursorTracker?.get_for_display?.(global.display);
        if (!tracker)
            return;
        const id = tracker.connect('position-invalidated', () => {
            if (!this._isAutohidePanel || this._dock.isPanelRevealed || !this._visibility.visible) {
                this._reveal.topHover(false);
                return;
            }
            if (Main.actionMode !== undefined && Main.actionMode !== Shell.ActionMode.NORMAL) {
                this._reveal.topHover(false);
                return;
            }
            const [x, y, mods] = global.get_pointer();
            const inStrip = (mods & BUTTON_MASK) === 0 &&
                isInTopCenterStrip(x, y, Main.layoutManager.primaryMonitor, HIDDEN_TOP_STRIP_HEIGHT);
            this._reveal.topHover(inStrip);
        });
        this._hiddenHoverWatch = [tracker, id];
    }

    _disconnectHiddenTopHoverWatch() {
        if (!this._hiddenHoverWatch)
            return;
        const [tracker, id] = this._hiddenHoverWatch;
        this._hiddenHoverWatch = null;
        tracker.disconnect(id);
    }

    _attachTopHover() {
        if (Main.panel) {
            if (!Main.panel.reactive)
                this._log.debug('Main.panel is not reactive; top hover events may be inactive');
            this._panelSignals.push(
                [Main.panel, Main.panel.connect('enter-event', (_a, event) => this._onPanelPointerEvent(event))],
                [Main.panel, Main.panel.connect('motion-event', (_a, event) => this._onPanelPointerEvent(event))],
                [Main.panel, Main.panel.connect('leave-event', (_a, event) => this._onPanelLeaveEvent(event))]
            );
        }
        if (Main.layoutManager) {
            this._panelSignals.push([
                Main.layoutManager,
                Main.layoutManager.connect('monitors-changed', () => this._reveal.topHover(false)),
            ]);
        }
    }

    _onPanelPointerEvent(event) {
        let x;
        let y;
        let mods = 0;
        if (typeof global?.get_pointer === 'function') {
            [x, y, mods] = global.get_pointer();
        } else if (typeof event?.get_coords === 'function') {
            [x, y] = event.get_coords();
        } else {
            this._reveal.topHover(false);
            return Clutter.EVENT_PROPAGATE;
        }
        this._evaluateTopHover(x, y, mods);
        return Clutter.EVENT_PROPAGATE;
    }

    _onPanelLeaveEvent(event) {
        const related = event?.get_related?.() ?? null;
        if (related && Main.panel?.contains?.(related))
            return this._onPanelPointerEvent(event);
        this._reveal.topHover(false);
        return Clutter.EVENT_PROPAGATE;
    }

    _evaluateTopHover(x, y, mods) {
        if (!Main.layoutManager.panelBox?.visible || (this._isAutohidePanel && !this._dock.isPanelRevealed)) {
            this._reveal.topHover(false);
            return;
        }
        if (Main.actionMode !== undefined && Main.actionMode !== Shell.ActionMode.NORMAL) {
            this._reveal.topHover(false);
            return;
        }
        if ((mods & BUTTON_MASK) !== 0) {
            this._reveal.topHover(false);
            return;
        }
        const hoverRect = this._dock.hoverRect;
        const inEligibleStrip = hoverRect
            ? isPointInRect(x, y, hoverRect)
            : isInTopCenterStrip(x, y, Main.layoutManager.primaryMonitor, Main.panel?.height ?? 0);
        this._reveal.topHover(inEligibleStrip);
    }

    _onDockChanged(size) {
        this._client.send({t: 'dock', w: size?.w ?? null, h: size?.h ?? null});
        this._reveal.panel(this._isPanelShown());
        this._syncHiddenTopHoverWatch();
    }

    _onVisibleChanged(visible) {
        this._layer.setShown(visible);
        this._client.send({t: 'visible', on: visible});
        this._reveal.visible(visible);
        this._syncPanelHold();
        this._syncKeyCapture();
    }

    // Tiến trình (re)start: nó không nhớ gì, gửi lại toàn bộ trạng thái.
    _onReady() {
        this._clientState = {expanded: false, view: 'hidden'};
        this._syncKeyCapture();
        this._dock.sync();
        const size = this._dock.size;
        if (size)
            this._client.send({t: 'dock', w: size.w, h: size.h});
        if (!this._visibility.visible)
            this._client.send({t: 'visible', on: false});
        this._dock.setExpanded(false);
        this._reveal.clientRestarted();
        this._reveal.panel(this._isPanelShown());
        this._lastClientHomeSlots = null;
        this._sendHomeSlots();
        this._features.onClientReady();
    }

    _sendHomeSlots() {
        if (!this._settings)
            return;
        const slots = this._settings.get_strv('home-slots');
        if (arraysEqual(slots, this._lastClientHomeSlots)) {
            this._lastClientHomeSlots = null;
            return;
        }
        this._lastClientHomeSlots = null;
        this._client.send({t: 'home_slots', slots});
    }

    _onMessage(msg) {
        if (this._features.route(msg))
            return;
        switch (msg.t) {
        case 'ready':
            this._onReady();
            break;
        case 'state':
            this._log.debug(`state expanded=${msg.expanded} view=${msg.view}`);
            this._clientState = {expanded: msg.expanded === true, view: msg.view ?? 'hidden'};
            this._dock.setExpanded(msg.expanded === true);
            this._reveal.expanded(msg.expanded === true);
            this._syncKeyCapture();
            break;
        case 'hover':
            this._reveal.hover(msg.on === true);
            break;
        case 'glass':
            this._lastGlass = isGlassRect(msg.rect) ? msg.rect : null;
            if (msg.rect !== null && this._lastGlass === null)
                this._log.warn(`invalid glass rect ${JSON.stringify(msg.rect)}`);
            this._glass.update(this._lastGlass);
            break;
        case 'activity':
            this._reveal.activity(msg.on === true, msg.kind ?? null);
            break;
        case 'home_slots':
            if (Array.isArray(msg.slots) && msg.slots.every(s => typeof s === 'string') && this._settings) {
                const current = this._settings.get_strv('home-slots');
                if (!arraysEqual(current, msg.slots)) {
                    this._lastClientHomeSlots = [...msg.slots];
                    this._settings.set_strv('home-slots', msg.slots);
                }
            }
            break;
        case 'log':
            (this._log[msg.level] ?? this._log.info)(`client: ${msg.msg}`);
            break;
        default:
            this._log.warn(`unknown message type '${msg.t}'`);
        }
    }

    _syncKeyCapture() {
        const shouldCapture = Boolean(this._clientState.expanded && this._visibility.visible);
        if (!shouldCapture) {
            this._disconnectStageKeyCapture();
            return;
        }
        if (this._stageKeyCaptureId || typeof global?.stage?.connect !== 'function')
            return;
        this._stageKeyCaptureId = global.stage.connect(
            'captured-event',
            (_stage, event) => this._onStageCapturedEvent(event),
        );
    }

    _disconnectStageKeyCapture() {
        if (this._stageKeyCaptureId && typeof global?.stage?.disconnect === 'function')
            global.stage.disconnect(this._stageKeyCaptureId);
        this._stageKeyCaptureId = 0;
    }

    _onStageCapturedEvent(event) {
        if (!this._clientState.expanded || !this._visibility.visible)
            return Clutter.EVENT_PROPAGATE;
        if (event.type() !== Clutter.EventType.KEY_PRESS)
            return Clutter.EVENT_PROPAGATE;
        if (Main.actionMode !== undefined && Main.actionMode !== Shell.ActionMode.NORMAL)
            return Clutter.EVENT_PROPAGATE;
        if (this._layer.window && global.display.focus_window === this._layer.window)
            return Clutter.EVENT_PROPAGATE;
        if (!this._reveal.state.hovered)
            return Clutter.EVENT_PROPAGATE;
        const modMask = Clutter.ModifierType.SHIFT_MASK |
            Clutter.ModifierType.CONTROL_MASK |
            Clutter.ModifierType.MOD1_MASK |
            Clutter.ModifierType.SUPER_MASK;
        if ((event.get_state() & modMask) !== 0)
            return Clutter.EVENT_PROPAGATE;
        const sym = event.get_key_symbol();
        if (sym === Clutter.KEY_Left || sym === Clutter.KEY_KP_Left) {
            this._client.send({t: 'step_tab', dir: 'prev'});
            return Clutter.EVENT_STOP;
        }
        if (sym === Clutter.KEY_Right || sym === Clutter.KEY_KP_Right) {
            this._client.send({t: 'step_tab', dir: 'next'});
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    }
}

function primaryMonitorInfo() {
    const {primaryIndex, primaryMonitor} = Main.layoutManager;
    return {
        w: primaryMonitor.width,
        h: primaryMonitor.height,
        scale: global.display.get_monitor_scale(primaryIndex),
    };
}

function isGlassRect(rect) {
    return Array.isArray(rect) && rect.length === 5 && rect.every(v => Number.isFinite(v) && v >= 0);
}

function arraysEqual(a, b) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((v, i) => v === b[i]);
}
