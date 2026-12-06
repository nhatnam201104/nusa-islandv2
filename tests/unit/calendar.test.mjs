import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

import {
    DEFAULT_BREAK_MIN,
    DEFAULT_FOCUS_MIN,
    MAX_BREAK_MIN,
    MAX_FOCUS_MIN,
    MIN_BREAK_MIN,
    MIN_FOCUS_MIN,
    PREFIX,
    configToWire,
    create,
    normalizeCalendarConfig,
    readCalendarSettings,
} from '../../extension/features/calendar.js';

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

function createMockEnv({
    syncEds = true,
    focusMin = 25,
    breakMin = 5,
    sound = true,
} = {}) {
    const sent = [];
    const logs = [];
    const soundCalls = [];
    const emitter = createSignalEmitter();
    const values = {
        'calendar-sync-eds': syncEds,
        'timer-focus-minutes': focusMin,
        'timer-break-minutes': breakMin,
        'timer-sound': sound,
    };

    const settings = {
        get_boolean: key => Boolean(values[key]),
        get_int: key => values[key],
        setBool(key, val) {
            values[key] = val;
            emitter.emit(`changed::${key}`);
        },
        setInt(key, val) {
            values[key] = val;
            emitter.emit(`changed::${key}`);
        },
        connect: emitter.connect.bind(emitter),
        disconnect: emitter.disconnect.bind(emitter),
        listenerCount: emitter.listenerCount.bind(emitter),
    };

    const shell = {
        globalDisplay: {
            get_sound_player: () => ({
                play_from_theme(themeName, desc, cancellable) {
                    soundCalls.push({themeName, desc, cancellable});
                },
            }),
        },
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
        soundCalls,
        settings,
        shell,
        send: msg => sent.push(msg),
        log,
    };
}

test('module exports match contract and contain no top-level gi/resource imports', () => {
    assert.equal(PREFIX, 'calendar');
    assert.equal(MIN_FOCUS_MIN, 5);
    assert.equal(MAX_FOCUS_MIN, 60);
    assert.equal(DEFAULT_FOCUS_MIN, 25);
    assert.equal(MIN_BREAK_MIN, 1);
    assert.equal(MAX_BREAK_MIN, 30);
    assert.equal(DEFAULT_BREAK_MIN, 5);

    const src = readFileSync(new URL('../../extension/features/calendar.js', import.meta.url), 'utf8');
    assert.equal(/^\s*import\s+.*['"](?:gi:\/\/|resource:\/\/\/)/m.test(src), false);
});

test('normalizeCalendarConfig, readCalendarSettings, and configToWire clamp and format cleanly', () => {
    assert.deepEqual(normalizeCalendarConfig(null), {
        syncEds: true,
        focusMin: 25,
        breakMin: 5,
        sound: true,
    });
    assert.deepEqual(
        normalizeCalendarConfig({syncEds: false, focusMin: 2, breakMin: 99, sound: false}),
        {syncEds: false, focusMin: 5, breakMin: 30, sound: false},
    );
    assert.deepEqual(
        normalizeCalendarConfig({focusMin: 120, breakMin: 0}),
        {syncEds: true, focusMin: 60, breakMin: 1, sound: true},
    );

    const env = createMockEnv({syncEds: false, focusMin: 40, breakMin: 10, sound: false});
    const cfg = readCalendarSettings(env.settings);
    assert.deepEqual(cfg, {syncEds: false, focusMin: 40, breakMin: 10, sound: false});
    assert.deepEqual(configToWire(cfg), {
        t: 'calendar.config',
        sync_eds: false,
        focus_min: 40,
        break_min: 10,
        sound: false,
    });
});

test('calendar feature syncs all 4 GSettings keys, tracks timer_state, and plays sound on timer_done', () => {
    const env = createMockEnv({syncEds: true, focusMin: 25, breakMin: 5, sound: true});
    const feat = create({
        send: env.send,
        log: env.log,
        settings: env.settings,
        shell: env.shell,
    });

    assert.equal(feat.latestTimerState(), null);
    assert.equal(feat.stats().signalCount, 4);

    // onClientReady đồng bộ config ban đầu.
    feat.onClientReady();
    assert.deepEqual(env.sent.shift(), {
        t: 'calendar.config',
        sync_eds: true,
        focus_min: 25,
        break_min: 5,
        sound: true,
    });

    // Đổi cả 4 khoá GSettings đều gửi calendar.config cập nhật.
    env.settings.setBool('calendar-sync-eds', false);
    env.settings.setInt('timer-focus-minutes', 35);
    env.settings.setInt('timer-break-minutes', 10);
    env.settings.setBool('timer-sound', false);
    assert.equal(env.sent.length, 4);
    assert.deepEqual(env.sent.at(-1), {
        t: 'calendar.config',
        sync_eds: false,
        focus_min: 35,
        break_min: 10,
        sound: false,
    });

    // Nhận calendar.timer_state cập nhật latestTimerState() & stats().
    feat.onMessage({
        t: 'calendar.timer_state',
        phase: 'running',
        mode: 'focus',
        total_ms: 1_500_000,
        remaining_ms: 1_490_000,
        at_ms: 50_000,
    });
    assert.deepEqual(feat.latestTimerState(), {
        t: 'calendar.timer_state',
        phase: 'running',
        mode: 'focus',
        total_ms: 1_500_000,
        remaining_ms: 1_490_000,
        at_ms: 50_000,
    });

    // Nhận calendar.timer_done với play_sound = false -> không phát âm thanh.
    feat.onMessage({t: 'calendar.timer_done', mode: 'focus', play_sound: false});
    assert.equal(env.soundCalls.length, 0);

    // Nhận calendar.timer_done với play_sound = true -> gọi play_from_theme('complete', 'Timer', null).
    feat.onMessage({t: 'calendar.timer_done', mode: 'break', play_sound: true});
    assert.equal(env.soundCalls.length, 1);
    assert.deepEqual(env.soundCalls[0], {
        themeName: 'complete',
        desc: 'Timer',
        cancellable: null,
    });
    assert.equal(feat.stats().timerDoneCount, 2);
    assert.equal(feat.stats().soundsPlayedCount, 1);

    // Log chỉ ở mức debug và sạch.
    for (const entry of env.logs) {
        assert.equal(entry.level, 'debug');
        assert.equal(/error|failed/i.test(entry.msg), false);
    }

    feat.destroy();
    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(feat.latestTimerState(), null);
});

test('20 create/destroy cycles leak zero settings signals', () => {
    const env = createMockEnv();
    for (let i = 0; i < 20; i++) {
        const feat = create({
            send: env.send,
            log: env.log,
            settings: env.settings,
            shell: env.shell,
        });
        assert.equal(env.settings.listenerCount(), 4);
        feat.destroy();
        assert.equal(env.settings.listenerCount(), 0);
    }
});
