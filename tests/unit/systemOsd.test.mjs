// Kiểm thử đơn vị cho phần chặn OSD của `extension/features/system.js` (Mốc 3, T8).
// Chạy trực tiếp bằng `node --test tests/unit/systemOsd.test.mjs`.

import assert from 'node:assert/strict';
import test from 'node:test';

import {
    classifyOsdIcon,
    normalizeOsdLevel,
    parseOsdIcon,
    shouldTakeoverOsd,
    create,
} from '../../extension/features/system.js';

function makeSignalTarget(initial = {}) {
    let nextId = 1;
    const listeners = new Map();
    return {
        ...initial,
        connect(signal, fn) {
            const id = nextId++;
            listeners.set(id, {signal, fn});
            return id;
        },
        disconnect(id) {
            listeners.delete(id);
        },
        emit(signal, ...args) {
            for (const entry of listeners.values()) {
                if (entry.signal === signal)
                    entry.fn(this, ...args);
            }
        },
        listenerCount(signal = null) {
            if (!signal)
                return listeners.size;
            return [...listeners.values()].filter(e => e.signal === signal).length;
        },
    };
}

function makeFakeShell({
    primaryIndex = 0,
    monitorCount = 2,
    overviewVisible = false,
    inFullscreen = false,
    isLocked = false,
} = {}) {
    const nativeShown = [];
    const origShowCalls = [];
    const origShowAllCalls = [];
    const cancelledWindows = [];

    const osdWindows = Array.from({length: monitorCount}, (_, idx) => ({
        cancel() {
            cancelledWindows.push(idx);
        },
    }));

    function origShow(icon, label, levels) {
        origShowCalls.push({icon, label, levels});
    }

    function origShowAll(icon, label, level, maxLevel) {
        origShowAllCalls.push({icon, label, level, maxLevel});
    }

    const osdWindowManager = {
        _osdWindows: osdWindows,
        _showOsdWindow(idx, icon, label, level, maxLevel) {
            nativeShown.push({idx, icon, label, level, maxLevel});
        },
        show: origShow,
        showAll: origShowAll,
    };

    const overview = makeSignalTarget({visible: overviewVisible});
    const globalDisplay = makeSignalTarget();
    const primaryMonitor = {inFullscreen};
    const layoutManager = makeSignalTarget({primaryIndex, primaryMonitor});
    const sessionMode = {isLocked};

    return {
        shell: {
            Main: {osdWindowManager, overview, layoutManager, sessionMode},
            globalDisplay,
        },
        osdWindowManager,
        origShow,
        origShowAll,
        overview,
        globalDisplay,
        layoutManager,
        sessionMode,
        primaryMonitor,
        nativeShown,
        origShowCalls,
        origShowAllCalls,
        cancelledWindows,
    };
}

function makeIcon(names) {
    return {
        get_names: () => names,
        to_string: () => names[0] ?? '',
    };
}

function makeLog() {
    const entries = [];
    return {
        entries,
        log: {
            debug: m => entries.push(['debug', m]),
            info: m => entries.push(['info', m]),
            warn: m => entries.push(['warn', m]),
            error: m => entries.push(['error', m]),
        },
    };
}

test('classifyOsdIcon and parseOsdIcon classify volume, mic, brightness, muted, and unknown', () => {
    assert.equal(classifyOsdIcon(makeIcon(['audio-volume-medium-symbolic'])), 'volume');
    assert.equal(classifyOsdIcon(makeIcon(['microphone-sensitivity-high-symbolic'])), 'mic');
    assert.equal(classifyOsdIcon(makeIcon(['audio-input-microphone-muted-symbolic'])), 'mic');
    assert.equal(classifyOsdIcon('display-brightness-symbolic'), 'brightness');
    assert.equal(classifyOsdIcon({to_string: () => 'input-tablet-symbolic'}), null);
    assert.equal(classifyOsdIcon(null), null);

    assert.deepEqual(parseOsdIcon(makeIcon(['audio-volume-muted-symbolic', 'audio-volume-muted'])), {
        kind: 'volume',
        muted: true,
        icon: 'audio-volume-muted-symbolic',
    });
    assert.deepEqual(parseOsdIcon(makeIcon(['microphone-sensitivity-muted-symbolic'])), {
        kind: 'mic',
        muted: true,
        icon: 'microphone-sensitivity-muted-symbolic',
    });
    assert.deepEqual(parseOsdIcon(makeIcon(['display-brightness-symbolic'])), {
        kind: 'brightness',
        muted: false,
        icon: 'display-brightness-symbolic',
    });
    assert.equal(parseOsdIcon(makeIcon(['touchpad-disabled-symbolic'])), null);
});

test('normalizeOsdLevel safely handles undefined, null, negative, over-amplified, and maxLevel', () => {
    assert.equal(normalizeOsdLevel(undefined), 0.0);
    assert.equal(normalizeOsdLevel(null), 0.0);
    assert.equal(normalizeOsdLevel(Number.NaN), 0.0);
    assert.equal(normalizeOsdLevel(-0.5), 0.0);
    assert.equal(normalizeOsdLevel(0.65, -1), 0.65);
    assert.equal(normalizeOsdLevel(1.25, 1.5), 1.25);
    assert.equal(normalizeOsdLevel(2.4, 1.5), 1.5);
    assert.equal(normalizeOsdLevel(50, 100), 0.5);
});

test('shouldTakeoverOsd requires enabled setting, unlocked session, and visible layer', () => {
    assert.equal(shouldTakeoverOsd(), true);
    assert.equal(shouldTakeoverOsd({takeoverEnabled: false}), false);
    assert.equal(shouldTakeoverOsd({overviewVisible: true}), false);
    assert.equal(shouldTakeoverOsd({primaryInFullscreen: true}), false);
    assert.equal(shouldTakeoverOsd({isLocked: true}), false);
    assert.equal(shouldTakeoverOsd({
        takeoverEnabled: true,
        overviewVisible: false,
        primaryInFullscreen: false,
        isLocked: false,
    }), true);
});

test('show() takes over primary monitor OSD and forwards remaining monitors if any', () => {
    const env = makeFakeShell({primaryIndex: 0, monitorCount: 2});
    const sent = [];
    const {log} = makeLog();
    const feat = create({send: m => sent.push(m), log, settings: null, shell: env.shell});

    // Chỉ màn hình chính -> chặn hoàn toàn, không gọi origShow.
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), 'Headphones', {
        0: {level: 0.72, maxLevel: 1},
    });
    assert.deepEqual(sent, [{
        t: 'system.osd',
        kind: 'volume',
        level: 0.72,
        muted: false,
        icon: 'audio-volume-high-symbolic',
        label: 'Headphones',
    }]);
    assert.deepEqual(env.cancelledWindows, [0]);
    assert.equal(env.origShowCalls.length, 0);

    // Chỉ màn hình phụ (showOne trên monitor 1) -> chuyển thẳng cho origShow, không bắn system.osd.
    env.osdWindowManager.show(makeIcon(['audio-volume-medium-symbolic']), null, {
        1: {level: 0.4, maxLevel: 1},
    });
    assert.equal(sent.length, 1);
    assert.equal(env.origShowCalls.length, 1);

    // Cả màn hình chính và phụ -> chặn màn hình chính, chuyển tiếp màn hình phụ sang origShow.
    env.osdWindowManager.show(makeIcon(['display-brightness-symbolic']), null, [
        {level: undefined, maxLevel: -1},
        {level: 0.8, maxLevel: 1},
    ]);
    assert.equal(sent.length, 2);
    assert.equal(sent[1].kind, 'brightness');
    assert.equal(sent[1].level, 0.0);
    assert.equal(env.origShowCalls.length, 2);
    assert.equal(env.origShowCalls[1].levels[0], undefined);
    assert.deepEqual(env.origShowCalls[1].levels[1], {level: 0.8, maxLevel: 1});

    feat.destroy();
});

test('showAll() cancels primary window only and draws secondary windows', () => {
    const env = makeFakeShell({primaryIndex: 0, monitorCount: 3});
    const sent = [];
    const {log} = makeLog();
    const feat = create({send: m => sent.push(m), log, settings: null, shell: env.shell});

    env.osdWindowManager.showAll(makeIcon(['microphone-sensitivity-muted-symbolic']), 'Mic', 0.5, -1);
    assert.deepEqual(sent, [{
        t: 'system.osd',
        kind: 'mic',
        level: 0.5,
        muted: true,
        icon: 'microphone-sensitivity-muted-symbolic',
        label: 'Mic',
    }]);
    assert.deepEqual(env.cancelledWindows, [0]);
    assert.deepEqual(env.nativeShown.map(x => x.idx), [1, 2]);
    assert.equal(env.origShowAllCalls.length, 0);

    feat.destroy();
});

test('fullscreen, overview, unknown icon, and setting toggle pass through to native OSD', () => {
    const env = makeFakeShell({primaryIndex: 0, monitorCount: 1});
    const sent = [];
    let takeover = true;
    const settings = makeSignalTarget({
        get_boolean: key => (key === 'system-takeover-osd' ? takeover : true),
    });
    const {log} = makeLog();
    const feat = create({send: m => sent.push(m), log, settings, shell: env.shell});

    // Fullscreen -> cho qua.
    env.primaryMonitor.inFullscreen = true;
    env.globalDisplay.emit('in-fullscreen-changed');
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), null, [{level: 0.5}]);
    env.osdWindowManager.showAll(makeIcon(['display-brightness-symbolic']), null, 0.5, 1);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 1);
    assert.equal(env.origShowAllCalls.length, 1);

    // Thoát fullscreen, bật overview (`showing` trước khi `visible` đổi) -> cho qua.
    env.primaryMonitor.inFullscreen = false;
    env.overview.emit('showing');
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), null, [{level: 0.5}]);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 2);

    // Đóng overview, khoá màn hình -> cho qua OSD gốc.
    env.overview.emit('hidden');
    env.sessionMode.isLocked = true;
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), null, [{level: 0.5}]);
    env.osdWindowManager.showAll(makeIcon(['display-brightness-symbolic']), null, 0.5, 1);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 3);
    assert.equal(env.origShowAllCalls.length, 2);

    // Mở khoá, tắt setting `system-takeover-osd` -> cho qua.
    env.sessionMode.isLocked = false;
    takeover = false;
    settings.emit('changed::system-takeover-osd');
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), null, [{level: 0.5}]);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 4);

    // Bật lại setting, icon lạ -> cho qua.
    takeover = true;
    settings.emit('changed::system-takeover-osd');
    env.osdWindowManager.show(makeIcon(['input-tablet-symbolic']), 'Tablet', [{level: 0.5}]);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 5);

    // Icon hợp lệ khi thoả mọi điều kiện -> chặn.
    env.osdWindowManager.show(makeIcon(['audio-volume-low-symbolic']), null, [{level: 0.2}]);
    assert.equal(sent.length, 1);

    feat.destroy();
    assert.equal(settings.listenerCount(), 0);
    assert.equal(env.overview.listenerCount(), 0);
    assert.equal(env.globalDisplay.listenerCount(), 0);
    assert.equal(env.layoutManager.listenerCount(), 0);
});

test('destroy() unconditionally restores original show and showAll methods', () => {
    const env = makeFakeShell({primaryIndex: 0, monitorCount: 1});
    const sent = [];
    const {log} = makeLog();
    const feat = create({send: m => sent.push(m), log, settings: null, shell: env.shell});

    assert.notEqual(env.osdWindowManager.show, env.origShow);
    assert.notEqual(env.osdWindowManager.showAll, env.origShowAll);

    feat.destroy();

    assert.equal(env.osdWindowManager.show, env.origShow);
    assert.equal(env.osdWindowManager.showAll, env.origShowAll);

    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), null, [{level: 0.8}]);
    env.osdWindowManager.showAll(makeIcon(['display-brightness-symbolic']), null, 0.9, 1);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 1);
    assert.equal(env.origShowAllCalls.length, 1);
});

test('adversarial OSD inputs: non-zero primaryIndex, null/NaN/1.5 levels, and rapid create->destroy before import resolves', async () => {
    // Màn hình chính ở index = 1 trong hệ 3 màn hình: show() chỉ màn phụ 0 không chặn, showAll() chỉ huỷ window 1.
    const env = makeFakeShell({primaryIndex: 1, monitorCount: 3});
    const sent = [];
    const {entries, log} = makeLog();
    const feat = create({send: m => sent.push(m), log, settings: null, shell: env.shell});

    // Chỉ màn phụ 0 -> đẩy sang origShow, không gửi system.osd.
    env.osdWindowManager.show(makeIcon(['audio-volume-medium-symbolic']), null, [{level: 0.4, maxLevel: 1}]);
    assert.equal(sent.length, 0);
    assert.equal(env.origShowCalls.length, 1);

    // Màn chính 1 với level=null, 1.5, NaN đều chuẩn hoá an toàn.
    env.osdWindowManager.show(makeIcon(['audio-volume-muted-symbolic']), 'Muted', {1: {level: null}});
    env.osdWindowManager.show(makeIcon(['audio-volume-high-symbolic']), 'Boost', {1: {level: 1.5, maxLevel: 1.5}});
    env.osdWindowManager.show(makeIcon(['display-brightness-symbolic']), null, {1: {level: Number.NaN}});
    assert.deepEqual(sent.map(m => m.level), [0.0, 1.5, 0.0]);
    assert.deepEqual(env.cancelledWindows, [1, 1, 1]);

    // showAll() khi primaryIndex=1 chỉ huỷ window 1 và vẽ window 0, 2.
    env.osdWindowManager.showAll(makeIcon(['display-brightness-symbolic']), null, Number.NaN, 1);
    assert.equal(sent.at(-1).level, 0.0);
    assert.deepEqual(env.cancelledWindows, [1, 1, 1, 1]);
    assert.deepEqual(env.nativeShown.map(x => x.idx), [0, 2]);
    assert.equal(env.origShowAllCalls.length, 0);

    feat.destroy();

    // create({shell: null}) rồi destroy() ngay trước khi async import() kết thúc: không reject và không log info+.
    const rapidLogs = makeLog();
    const rapid = create({send: () => {}, log: rapidLogs.log, settings: null, shell: null});
    rapid.destroy();
    await new Promise(resolve => setTimeout(resolve, 10));
    const nonDebugRapid = rapidLogs.entries.filter(([lvl]) => lvl !== 'debug');
    assert.equal(nonDebugRapid.length, 0);
    assert.equal(entries.filter(([lvl]) => lvl !== 'debug').length, 0);
});
