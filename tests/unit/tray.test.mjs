import test from 'node:test';
import assert from 'node:assert/strict';

import {
    DEFAULT_MAX_ITEMS,
    DND_HOVER_DELAY_MS,
    DND_STRIP_WIDTH,
    MAX_MAX_ITEMS,
    MIN_MAX_ITEMS,
    PREFIX,
    canAutoOpenTray,
    create,
    isInTrayDndStrip,
    normalizeMaxItems,
} from '../../extension/features/tray.js';

function createSignalEmitter() {
    let nextId = 1;
    const handlers = new Map();
    return {
        connect(signal, fn) {
            const id = nextId++;
            handlers.set(id, {signal, fn});
            return id;
        },
        disconnect(id) {
            handlers.delete(id);
        },
        emit(signal, ...args) {
            for (const entry of [...handlers.values()]) {
                if (entry.signal === signal)
                    entry.fn(this, ...args);
            }
        },
        listenerCount(signal = null) {
            if (!signal)
                return handlers.size;
            let n = 0;
            for (const entry of handlers.values()) {
                if (entry.signal === signal)
                    n++;
            }
            return n;
        },
    };
}

function createFakeTimers() {
    let now = 0;
    let nextId = 1;
    const pending = new Map();
    return {
        add(ms, fn) {
            const id = nextId++;
            pending.set(id, {fireAt: now + ms, fn});
            return id;
        },
        remove(id) {
            pending.delete(id);
        },
        advanceBy(ms) {
            const target = now + ms;
            while (true) {
                let earliestId = null;
                let earliestTime = Infinity;
                for (const [id, entry] of pending.entries()) {
                    if (entry.fireAt <= target && entry.fireAt < earliestTime) {
                        earliestTime = entry.fireAt;
                        earliestId = id;
                    }
                }
                if (earliestId === null)
                    break;
                const entry = pending.get(earliestId);
                pending.delete(earliestId);
                now = entry.fireAt;
                entry.fn();
            }
            now = target;
        },
        activeCount() {
            return pending.size;
        },
    };
}

function createMockEnv({
    enabled = true,
    dndAutoOpen = true,
    maxItems = 50,
    isLocked = false,
    shieldLocked = false,
    overviewVisible = false,
    inFullscreen = false,
    panelHeight = 32,
} = {}) {
    const sent = [];
    const logs = [];
    const timers = createFakeTimers();

    const settingsEmitter = createSignalEmitter();
    const values = {
        'tray-enabled': enabled,
        'tray-dnd-auto-open': dndAutoOpen,
        'tray-max-items': maxItems,
    };
    const settings = {
        get_boolean: key => Boolean(values[key]),
        get_int: key => values[key],
        setBool(key, val) {
            values[key] = val;
            settingsEmitter.emit(`changed::${key}`);
        },
        setInt(key, val) {
            values[key] = val;
            settingsEmitter.emit(`changed::${key}`);
        },
        connect: settingsEmitter.connect.bind(settingsEmitter),
        disconnect: settingsEmitter.disconnect.bind(settingsEmitter),
        listenerCount: settingsEmitter.listenerCount.bind(settingsEmitter),
    };

    const selectionEmitter = createSignalEmitter();
    const selection = {
        connect: selectionEmitter.connect.bind(selectionEmitter),
        disconnect: selectionEmitter.disconnect.bind(selectionEmitter),
        emitOwnerChanged(selectionType, source) {
            selectionEmitter.emit('owner-changed', selectionType, source);
        },
        listenerCount: selectionEmitter.listenerCount.bind(selectionEmitter),
    };

    const displayEmitter = createSignalEmitter();
    const primaryMonitor = {x: 0, y: 0, width: 1920, height: 1080, inFullscreen};
    const panelBox = {visible: true};
    const layoutEmitter = createSignalEmitter();
    const layoutManager = {
        primaryMonitor,
        panelBox,
        connect: layoutEmitter.connect.bind(layoutEmitter),
        disconnect: layoutEmitter.disconnect.bind(layoutEmitter),
        listenerCount: layoutEmitter.listenerCount.bind(layoutEmitter),
    };

    const display = {
        get_selection: () => selection,
        connect: displayEmitter.connect.bind(displayEmitter),
        disconnect: displayEmitter.disconnect.bind(displayEmitter),
        listenerCount: displayEmitter.listenerCount.bind(displayEmitter),
        setFullscreen(on) {
            primaryMonitor.inFullscreen = on;
            displayEmitter.emit('in-fullscreen-changed');
        },
    };

    const overviewEmitter = createSignalEmitter();
    const overview = {
        visible: overviewVisible,
        connect: overviewEmitter.connect.bind(overviewEmitter),
        disconnect: overviewEmitter.disconnect.bind(overviewEmitter),
        listenerCount: overviewEmitter.listenerCount.bind(overviewEmitter),
        setVisible(on) {
            this.visible = on;
            overviewEmitter.emit(on ? 'showing' : 'hidden');
        },
    };

    const sessionEmitter = createSignalEmitter();
    const sessionMode = {
        isLocked,
        connect: sessionEmitter.connect.bind(sessionEmitter),
        disconnect: sessionEmitter.disconnect.bind(sessionEmitter),
        listenerCount: sessionEmitter.listenerCount.bind(sessionEmitter),
        setLocked(locked) {
            this.isLocked = locked;
            sessionEmitter.emit('updated');
        },
    };

    const shieldEmitter = createSignalEmitter();
    const screenShield = {
        locked: shieldLocked,
        connect: shieldEmitter.connect.bind(shieldEmitter),
        disconnect: shieldEmitter.disconnect.bind(shieldEmitter),
        listenerCount: shieldEmitter.listenerCount.bind(shieldEmitter),
        setLocked(locked) {
            this.locked = locked;
            shieldEmitter.emit('active-changed');
        },
    };

    let pointer = [960, 500];
    const trackerEmitter = createSignalEmitter();
    const cursorTracker = {
        connect: trackerEmitter.connect.bind(trackerEmitter),
        disconnect: trackerEmitter.disconnect.bind(trackerEmitter),
        listenerCount: trackerEmitter.listenerCount.bind(trackerEmitter),
        moveTo(x, y) {
            pointer = [x, y];
            trackerEmitter.emit('position-invalidated');
        },
    };

    const globalObj = {
        display,
        get_pointer: () => [pointer[0], pointer[1], 0],
    };

    const shell = {
        Meta: {
            SelectionType: {
                SELECTION_PRIMARY: 0,
                SELECTION_CLIPBOARD: 1,
                SELECTION_DND: 2,
            },
        },
        Main: {
            overview,
            sessionMode,
            screenShield,
            layoutManager,
            panel: {height: panelHeight},
        },
        global: globalObj,
        globalDisplay: display,
        selection,
        cursorTracker,
        timers,
    };

    const log = {
        debug: msg => logs.push({level: 'debug', msg}),
        info: msg => logs.push({level: 'info', msg}),
        warn: msg => logs.push({level: 'warn', msg}),
        error: msg => logs.push({level: 'error', msg}),
    };

    return {
        sent,
        logs,
        timers,
        settings,
        selection,
        display,
        primaryMonitor,
        overview,
        sessionMode,
        screenShield,
        layoutManager,
        cursorTracker,
        shell,
        send: msg => sent.push(msg),
        log,
    };
}

test('pure helpers normalizeMaxItems, isInTrayDndStrip, and canAutoOpenTray work accurately', () => {
    assert.equal(PREFIX, 'tray');
    assert.equal(MIN_MAX_ITEMS, 10);
    assert.equal(MAX_MAX_ITEMS, 200);
    assert.equal(DEFAULT_MAX_ITEMS, 50);
    assert.equal(DND_HOVER_DELAY_MS, 250);
    assert.equal(DND_STRIP_WIDTH, 290);

    assert.equal(normalizeMaxItems(undefined), 50);
    assert.equal(normalizeMaxItems(Number.NaN), 50);
    assert.equal(normalizeMaxItems(3), 10);
    assert.equal(normalizeMaxItems(75.9), 75);
    assert.equal(normalizeMaxItems(999), 200);

    const monitor = {x: 100, y: 20, width: 1920, height: 1080};
    // Tâm monitor: 100 + (1920 - 290) / 2 = 915 .. 1205, y in [20, 20 + 32 + 4 = 56].
    assert.equal(isInTrayDndStrip(915, 20, monitor, 32), true);
    assert.equal(isInTrayDndStrip(1060, 56, monitor, 32), true);
    assert.equal(isInTrayDndStrip(914, 25, monitor, 32), false);
    assert.equal(isInTrayDndStrip(1205, 25, monitor, 32), false);
    assert.equal(isInTrayDndStrip(1060, 57, monitor, 32), false);
    assert.equal(isInTrayDndStrip(1060, 19, monitor, 32), false);
    assert.equal(isInTrayDndStrip(1060, 20, null, 32), false);

    assert.equal(canAutoOpenTray({dndActive: true}), true);
    assert.equal(canAutoOpenTray({dndActive: false}), false);
    assert.equal(canAutoOpenTray({dndActive: true, trayEnabled: false}), false);
    assert.equal(canAutoOpenTray({dndActive: true, trayDndAutoOpen: false}), false);
    assert.equal(canAutoOpenTray({dndActive: true, isLocked: true}), false);
    assert.equal(canAutoOpenTray({dndActive: true, overviewVisible: true}), false);
    assert.equal(canAutoOpenTray({dndActive: true, primaryInFullscreen: true}), false);
});

test('tray filters SELECTION_DND vs clipboard/primary/window drag and opens after 250ms dwell', () => {
    const env = createMockEnv({maxItems: 80});
    const feat = create({
        send: env.send,
        log: env.log,
        settings: env.settings,
        shell: env.shell,
    });

    feat.onClientReady();
    assert.deepEqual(env.sent.shift(), {t: 'tray.config', enabled: true, max_items: 80});

    // PRIMARY (0), CLIPBOARD (1) và owner === null (kéo cửa sổ thường) bị bỏ qua.
    env.cursorTracker.moveTo(960, 10);
    env.selection.emitOwnerChanged(0, {});
    env.selection.emitOwnerChanged(1, {});
    env.selection.emitOwnerChanged(2, null);
    assert.equal(feat.stats().dndActive, false);
    assert.equal(env.timers.activeCount(), 0);
    assert.equal(env.cursorTracker.listenerCount(), 0);

    // SELECTION_DND với owner != null và con trỏ ở mép trên -> mở sau đúng 250 ms.
    env.selection.emitOwnerChanged(2, {id: 'nautilus-dnd'});
    assert.equal(feat.stats().dndActive, true);
    assert.equal(env.cursorTracker.listenerCount(), 1);
    assert.equal(env.timers.activeCount(), 1);

    env.timers.advanceBy(249);
    assert.equal(env.sent.length, 0);
    assert.equal(feat.stats().dndOpenCount, 0);

    env.timers.advanceBy(1);
    assert.deepEqual(env.sent.splice(0), [
        {t: 'tray.dnd_hover', active: true},
        {t: 'reveal', on: true, reason: 'hover'},
        {t: 'open', reason: 'click'},
    ]);
    assert.equal(feat.stats().dndOpenCount, 1);

    // Kết thúc DND gỡ tracker listener ngay.
    env.selection.emitOwnerChanged(2, null);
    assert.equal(feat.stats().dndActive, false);
    assert.equal(env.cursorTracker.listenerCount(), 0);

    // Cập nhật tray.status & thay đổi settings.
    feat.onMessage({t: 'tray.status', count: 4});
    assert.equal(feat.stats().itemCount, 4);

    env.settings.setInt('tray-max-items', 120);
    assert.deepEqual(env.sent.shift(), {t: 'tray.config', enabled: true, max_items: 120});
    env.settings.setBool('tray-enabled', false);
    assert.deepEqual(env.sent.shift(), {t: 'tray.config', enabled: false, max_items: 120});

    feat.destroy();
    assert.equal(env.selection.listenerCount(), 0);
    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(env.cursorTracker.listenerCount(), 0);
});

test('tray cancels 250ms timer when leaving strip early, ending DND, locking, overview, fullscreen, or disabling settings', () => {
    const env = createMockEnv();
    const feat = create({
        send: env.send,
        log: env.log,
        settings: env.settings,
        shell: env.shell,
    });

    // 1. Rời dải mép trên trước 250 ms -> huỷ timer.
    env.cursorTracker.moveTo(960, 10);
    feat._setDndActiveForTest(true);
    assert.equal(env.timers.activeCount(), 1);
    env.timers.advanceBy(200);
    env.cursorTracker.moveTo(960, 200);
    assert.equal(env.timers.activeCount(), 0);
    env.timers.advanceBy(300);
    assert.equal(env.sent.length, 0);
    feat._setDndActiveForTest(false);

    // 2. Khoá máy giữa chừng -> huỷ timer.
    env.cursorTracker.moveTo(960, 10);
    env.selection.emitOwnerChanged(2, {});
    assert.equal(env.timers.activeCount(), 1);
    env.sessionMode.setLocked(true);
    assert.equal(env.timers.activeCount(), 0);
    env.timers.advanceBy(300);
    assert.equal(env.sent.length, 0);
    env.sessionMode.setLocked(false);
    env.selection.emitOwnerChanged(2, null);

    // 3. Overview mở giữa chừng -> huỷ timer.
    env.cursorTracker.moveTo(960, 10);
    env.selection.emitOwnerChanged(2, {});
    assert.equal(env.timers.activeCount(), 1);
    env.overview.setVisible(true);
    assert.equal(env.timers.activeCount(), 0);
    env.timers.advanceBy(300);
    assert.equal(env.sent.length, 0);
    env.overview.setVisible(false);
    env.selection.emitOwnerChanged(2, null);

    // 4. Fullscreen hoặc tắt tray-dnd-auto-open -> không kích hoạt và huỷ timer.
    env.display.setFullscreen(true);
    env.selection.emitOwnerChanged(2, {});
    assert.equal(env.timers.activeCount(), 0);
    env.display.setFullscreen(false);
    env.selection.emitOwnerChanged(2, null);

    env.settings.setBool('tray-dnd-auto-open', false);
    env.selection.emitOwnerChanged(2, {});
    assert.equal(env.timers.activeCount(), 0);
    env.settings.setBool('tray-dnd-auto-open', true);
    assert.equal(env.timers.activeCount(), 1);
    env.timers.advanceBy(250);
    assert.equal(feat.stats().dndOpenCount, 1);

    feat.destroy();
    assert.equal(env.timers.activeCount(), 0);
});

test('20 enable/disable destroy cycles leak zero signals or timers', () => {
    const env = createMockEnv();
    for (let i = 0; i < 20; i++) {
        const feat = create({
            send: env.send,
            log: env.log,
            settings: env.settings,
            shell: env.shell,
        });
        env.cursorTracker.moveTo(960, 10);
        feat._setDndActiveForTest(true);
        assert.equal(env.timers.activeCount(), 1);
        feat.destroy();
        assert.equal(env.timers.activeCount(), 0);
    }

    assert.equal(env.selection.listenerCount(), 0);
    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(env.overview.listenerCount(), 0);
    assert.equal(env.sessionMode.listenerCount(), 0);
    assert.equal(env.screenShield.listenerCount(), 0);
    assert.equal(env.display.listenerCount(), 0);
    assert.equal(env.layoutManager.listenerCount(), 0);
    assert.equal(env.cursorTracker.listenerCount(), 0);
});
