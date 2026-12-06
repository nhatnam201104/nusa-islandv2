// Feature `tray` phía extension (Mốc 6b — Khay tệp kéo-thả).
// - Đồng bộ 3 khoá GSettings (`tray-enabled`, `tray-dnd-auto-open`, `tray-max-items`) qua `tray.config`.
// - Theo dõi `Meta.Selection` (`SELECTION_DND`, bỏ qua `owner === null` / kéo cửa sổ thường).
// - Khi giữ kéo tệp ở dải giữa mép trên (`290 px` quanh tâm, `y <= panelHeight + 4`) đủ `250 ms`,
//   gửi tuần tự `tray.dnd_hover` -> `reveal` -> `open(click)` để mở thẳng vào `View::Tray`.
// - Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng `node --test`.

export const PREFIX = 'tray';
export const MIN_MAX_ITEMS = 10;
export const MAX_MAX_ITEMS = 200;
export const DEFAULT_MAX_ITEMS = 50;
export const DND_HOVER_DELAY_MS = 250;
export const DND_STRIP_WIDTH = 290;

/**
 * Chuẩn hoá `tray-max-items` về số nguyên trong `[MIN_MAX_ITEMS, MAX_MAX_ITEMS]`.
 * @param {*} value
 * @returns {number}
 */
export function normalizeMaxItems(value) {
    if (typeof value !== 'number' || !Number.isFinite(value))
        return DEFAULT_MAX_ITEMS;
    const intVal = Math.trunc(value);
    return Math.min(MAX_MAX_ITEMS, Math.max(MIN_MAX_ITEMS, intVal));
}

/**
 * Kiểm tra con trỏ `(x, y)` có nằm trong dải giữa mép trên cho kéo-thả DND hay không.
 * @param {number} x
 * @param {number} y
 * @param {{x: number, y: number, width: number, height?: number}|null} monitor
 * @param {number} panelHeight
 * @param {number} [width]
 * @returns {boolean}
 */
export function isInTrayDndStrip(x, y, monitor, panelHeight, width = DND_STRIP_WIDTH) {
    if (!monitor || !Number.isFinite(x) || !Number.isFinite(y))
        return false;
    const h = Number.isFinite(panelHeight) ? Math.max(0, panelHeight) : 0;
    const x1 = monitor.x + Math.round((monitor.width - width) / 2);
    return y >= monitor.y && y <= monitor.y + h + 4 && x >= x1 && x < x1 + width;
}

/**
 * Kiểm tra toàn bộ điều kiện môi trường cho phép tự mở khay khi giữ DND ở mép trên.
 * @param {object} [ctx]
 * @returns {boolean}
 */
export function canAutoOpenTray({
    dndActive = false,
    trayEnabled = true,
    trayDndAutoOpen = true,
    isLocked = false,
    overviewVisible = false,
    primaryInFullscreen = false,
} = {}) {
    return Boolean(
        dndActive &&
        trayEnabled &&
        trayDndAutoOpen &&
        !isLocked &&
        !overviewVisible &&
        !primaryInFullscreen
    );
}

function makeGlibTimers(GLib) {
    return {
        add(ms, fn) {
            return GLib.timeout_add(GLib.PRIORITY_DEFAULT, Math.max(0, Math.round(ms)), () => {
                const keep = fn();
                return keep ? GLib.SOURCE_CONTINUE : GLib.SOURCE_REMOVE;
            });
        },
        remove(id) {
            if (id)
                GLib.source_remove(id);
        },
    };
}

/**
 * Khởi tạo feature `tray` phía extension.
 * Khi `shell === null`, nạp động `gi://GLib`, `gi://Meta` và `resource:///org/gnome/shell/ui/main.js`.
 * @param {{send?: (msg: object) => void, log?: object|null, settings?: object|null, shell?: object|null}} [ctx]
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let trayEnabled = settings?.get_boolean?.('tray-enabled') ?? true;
    let trayDndAutoOpen = settings?.get_boolean?.('tray-dnd-auto-open') ?? true;
    let maxItems = normalizeMaxItems(settings?.get_int?.('tray-max-items'));

    let dndActive = false;
    let openedThisDrag = false;
    let itemCount = 0;
    let dndOpenCount = 0;
    let hoverTimerId = 0;
    let overviewShowing = false;
    let testPointerOverride = null;

    let mainRef = null;
    let globalRef = null;
    let displayRef = null;
    let selectionRef = null;
    let selectionSignalId = 0;
    let cursorTracker = null;
    let cursorWatch = null;
    let dndSelectionType = 2;
    let timers = null;

    const trackedSignals = [];

    function trackSignal(obj, signal, handler) {
        if (!obj || typeof obj.connect !== 'function')
            return 0;
        const id = obj.connect(signal, handler);
        if (id !== undefined && id !== null && id !== 0)
            trackedSignals.push([obj, id]);
        return id ?? 0;
    }

    function readIsLocked() {
        return Boolean(mainRef?.sessionMode?.isLocked || mainRef?.screenShield?.locked);
    }

    function readOverviewVisible() {
        return Boolean(overviewShowing || mainRef?.overview?.visible);
    }

    function readPrimaryMonitor() {
        return mainRef?.layoutManager?.primaryMonitor ?? null;
    }

    function readPrimaryFullscreen() {
        return Boolean(readPrimaryMonitor()?.inFullscreen);
    }

    function readPanelHeight() {
        if (mainRef?.layoutManager?.panelBox?.visible === false)
            return 0;
        return mainRef?.panel?.height ?? 0;
    }

    function readPointer() {
        if (testPointerOverride !== null)
            return [testPointerOverride.x, testPointerOverride.y];
        if (typeof globalRef?.get_pointer === 'function') {
            const [x, y] = globalRef.get_pointer();
            return [x, y];
        }
        if (typeof cursorTracker?.get_pointer === 'function') {
            const res = cursorTracker.get_pointer();
            if (Array.isArray(res)) {
                const [first, second] = res;
                if (typeof first === 'number' && typeof second === 'number')
                    return [first, second];
                if (first && Number.isFinite(first.x) && Number.isFinite(first.y))
                    return [first.x, first.y];
            }
        }
        return null;
    }

    function canEvaluateDnd() {
        return canAutoOpenTray({
            dndActive,
            trayEnabled,
            trayDndAutoOpen,
            isLocked: readIsLocked(),
            overviewVisible: readOverviewVisible(),
            primaryInFullscreen: readPrimaryFullscreen(),
        });
    }

    function cancelHoverTimer() {
        if (hoverTimerId) {
            try {
                timers?.remove?.(hoverTimerId);
            } catch {
                // Timer có thể đã bị gỡ bởi vòng lặp bên ngoài.
            }
            hoverTimerId = 0;
        }
    }

    function disconnectCursorWatch() {
        if (!cursorWatch)
            return;
        const [tracker, id] = cursorWatch;
        cursorWatch = null;
        try {
            tracker?.disconnect?.(id);
        } catch {
            // Tracker có thể đã bị huỷ trước.
        }
    }

    function ensureCursorWatch() {
        if (destroyed || cursorWatch || !cursorTracker || typeof cursorTracker.connect !== 'function')
            return;
        const id = cursorTracker.connect('position-invalidated', () => {
            evaluatePointer();
        });
        if (id !== undefined && id !== null && id !== 0)
            cursorWatch = [cursorTracker, id];
    }

    function syncConfig() {
        if (destroyed)
            return;
        send({t: 'tray.config', enabled: trayEnabled, max_items: maxItems});
    }

    function evaluatePointer() {
        if (destroyed || !canEvaluateDnd() || openedThisDrag) {
            cancelHoverTimer();
            return;
        }
        const pos = readPointer();
        if (!pos || !isInTrayDndStrip(pos[0], pos[1], readPrimaryMonitor(), readPanelHeight())) {
            cancelHoverTimer();
            return;
        }
        if (hoverTimerId || !timers)
            return;
        hoverTimerId = timers.add(DND_HOVER_DELAY_MS, () => {
            hoverTimerId = 0;
            if (destroyed || openedThisDrag || !canEvaluateDnd())
                return false;
            const livePos = readPointer();
            if (!livePos || !isInTrayDndStrip(livePos[0], livePos[1], readPrimaryMonitor(), readPanelHeight()))
                return false;
            openedThisDrag = true;
            dndOpenCount += 1;
            send({t: 'tray.dnd_hover', active: true});
            send({t: 'reveal', on: true, reason: 'hover'});
            send({t: 'open', reason: 'click'});
            return false;
        });
    }

    function setDndActive(active) {
        const next = Boolean(active);
        if (dndActive === next) {
            if (next)
                evaluatePointer();
            return;
        }
        dndActive = next;
        openedThisDrag = false;
        if (!next) {
            cancelHoverTimer();
            disconnectCursorWatch();
            return;
        }
        ensureCursorWatch();
        evaluatePointer();
    }

    function setup(env) {
        if (destroyed)
            return;

        const Main = env.Main ?? env;
        const Meta = env.Meta ?? null;
        const GLib = env.GLib ?? null;

        mainRef = Main;
        globalRef = env.global ?? globalThis.global ?? null;
        displayRef = env.globalDisplay ?? globalRef?.display ?? null;
        dndSelectionType = Meta?.SelectionType?.SELECTION_DND ?? 2;
        selectionRef = env.selection ?? displayRef?.get_selection?.() ?? null;
        cursorTracker = env.cursorTracker ?? (
            typeof globalRef?.backend?.get_cursor_tracker === 'function'
                ? globalRef.backend.get_cursor_tracker()
                : Meta?.CursorTracker?.get_for_display?.(displayRef)
        ) ?? null;
        timers = env.timers ?? (GLib ? makeGlibTimers(GLib) : null);

        trayEnabled = settings?.get_boolean?.('tray-enabled') ?? true;
        trayDndAutoOpen = settings?.get_boolean?.('tray-dnd-auto-open') ?? true;
        maxItems = normalizeMaxItems(settings?.get_int?.('tray-max-items'));
        overviewShowing = Boolean(Main?.overview?.visible);

        trackSignal(settings, 'changed::tray-enabled', () => {
            trayEnabled = settings?.get_boolean?.('tray-enabled') ?? true;
            syncConfig();
            evaluatePointer();
        });

        trackSignal(settings, 'changed::tray-dnd-auto-open', () => {
            trayDndAutoOpen = settings?.get_boolean?.('tray-dnd-auto-open') ?? true;
            evaluatePointer();
        });

        trackSignal(settings, 'changed::tray-max-items', () => {
            maxItems = normalizeMaxItems(settings?.get_int?.('tray-max-items'));
            syncConfig();
        });

        trackSignal(Main?.overview, 'showing', () => {
            overviewShowing = true;
            evaluatePointer();
        });
        trackSignal(Main?.overview, 'hidden', () => {
            overviewShowing = false;
            evaluatePointer();
        });

        const onStateGuardChange = () => evaluatePointer();
        trackSignal(Main?.sessionMode, 'updated', onStateGuardChange);
        trackSignal(Main?.screenShield, 'active-changed', onStateGuardChange);
        trackSignal(displayRef, 'in-fullscreen-changed', onStateGuardChange);
        trackSignal(Main?.layoutManager, 'monitors-changed', () => {
            cancelHoverTimer();
            evaluatePointer();
        });

        if (selectionRef && typeof selectionRef.connect === 'function') {
            selectionSignalId = selectionRef.connect(
                'owner-changed',
                (_sel, selectionType, selectionSource) => {
                    if (destroyed || selectionType !== dndSelectionType)
                        return;
                    setDndActive(selectionSource !== null && selectionSource !== undefined);
                },
            );
        }
    }

    async function initAsync() {
        const [glibMod, metaMod, Main] = await Promise.all([
            import('gi://GLib'),
            import('gi://Meta'),
            import('resource:///org/gnome/shell/ui/main.js'),
        ]);
        if (destroyed)
            return;
        setup({
            GLib: glibMod.default ?? glibMod,
            Meta: metaMod.default ?? metaMod,
            Main,
            global: globalThis.global ?? null,
            globalDisplay: globalThis.global?.display ?? null,
        });
    }

    if (shell !== null) {
        setup(shell);
    } else {
        initAsync().catch(e => {
            log?.debug?.(`tray init skipped: ${e?.message ?? e}`);
        });
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || msg.t !== 'tray.status')
                return;
            if (Number.isInteger(msg.count) && msg.count >= 0)
                itemCount = msg.count;
        },

        onClientReady() {
            syncConfig();
        },

        _setDndActiveForTest(active, coords = null) {
            if (destroyed)
                return;
            testPointerOverride =
                active && coords && Number.isFinite(coords.x) && Number.isFinite(coords.y)
                    ? {x: coords.x, y: coords.y}
                    : null;
            setDndActive(active);
        },

        stats() {
            return {
                itemCount,
                dndOpenCount,
                dndActive,
            };
        },

        destroy() {
            destroyed = true;
            dndActive = false;
            openedThisDrag = false;
            testPointerOverride = null;
            cancelHoverTimer();
            disconnectCursorWatch();
            if (selectionRef && selectionSignalId) {
                try {
                    selectionRef.disconnect(selectionSignalId);
                } catch {
                    // Selection có thể đã bị huỷ trước.
                }
            }
            selectionSignalId = 0;
            while (trackedSignals.length > 0) {
                const [obj, id] = trackedSignals.pop();
                try {
                    obj?.disconnect?.(id);
                } catch {
                    // Đối tượng có thể đã bị huỷ trước.
                }
            }
            selectionRef = null;
            cursorTracker = null;
            displayRef = null;
            globalRef = null;
            mainRef = null;
            timers = null;
        },
    };
}
