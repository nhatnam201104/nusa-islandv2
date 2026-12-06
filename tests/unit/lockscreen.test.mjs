import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

import {
    COLLAPSED_SIZE,
    EXPANDED_SIZE,
    EXPANDED_TIMER_ONLY_SIZE,
    EXPANDED_WITH_TIMER_SIZE,
    PREFIX,
    WATCHES,
    computeLockViewState,
    computeTopCenterPosition,
    create,
    extrapolatePositionMs,
    extrapolateTimerRemainingMs,
    formatDurationMs,
    normalizeMediaState,
    normalizeTimerState,
} from '../../extension/features/lockscreen.js';

function makePlayingMsg(overrides = {}) {
    return {
        t: 'media.state',
        player: 'firefox.instance_1_23',
        status: 'playing',
        title: 'Secret Song Title',
        artist: 'Private Artist Name',
        album: 'Private Album',
        art: '/tmp/cover.png',
        length_ms: 200_000,
        position_ms: 50_000,
        at_ms: 100_000,
        rate: 1.0,
        can: {
            play: true,
            pause: true,
            next: true,
            prev: true,
            seek: true,
            shuffle: false,
        },
        shuffle: false,
        ...overrides,
    };
}

function makeFakeSignalTarget(extra = {}) {
    const listeners = new Map();
    let nextId = 1;
    return {
        ...extra,
        connect(signal, fn) {
            const id = nextId++;
            if (!listeners.has(signal))
                listeners.set(signal, new Map());
            listeners.get(signal).set(id, fn);
            return id;
        },
        disconnect(id) {
            for (const map of listeners.values()) {
                if (map.delete(id))
                    return;
            }
        },
        emit(signal, ...args) {
            const map = listeners.get(signal);
            if (!map)
                return undefined;
            let last;
            for (const fn of [...map.values()])
                last = fn(this, ...args);
            return last;
        },
        listenerCount(signal) {
            if (signal)
                return listeners.get(signal)?.size ?? 0;
            let total = 0;
            for (const map of listeners.values())
                total += map.size;
            return total;
        },
    };
}

function createFakeShell({
    monitor = {x: 0, y: 0, width: 1280, height: 800},
    hasScreenShield = true,
    isLocked = false,
    existingFiles = new Set(['/tmp/cover.png']),
    monotonicUs = 100_000_000,
} = {}) {
    const timers = new Map();
    let nextTimerId = 1;
    let currentMonotonicUs = monotonicUs;
    const allActors = new Set();

    class FakeActor {
        constructor(props = {}) {
            this._signals = makeFakeSignalTarget();
            this._children = [];
            this._parent = null;
            this.x = 0;
            this.y = 0;
            this.width = 0;
            this.height = 0;
            this.visible = true;
            this.reactive = false;
            this.opacity = 255;
            this.destroyed = false;
            Object.assign(this, props);
            if (props.child)
                this.add_child(props.child);
            allActors.add(this);
        }

        connect(sig, fn) {
            return this._signals.connect(sig, fn);
        }

        disconnect(id) {
            return this._signals.disconnect(id);
        }

        emit(sig, ...args) {
            return this._signals.emit(sig, ...args);
        }

        listenerCount(sig) {
            return this._signals.listenerCount(sig);
        }

        add_child(child) {
            if (child._parent)
                child._parent.remove_child(child);
            child._parent = this;
            this._children.push(child);
            this.emit('child-added', child);
        }

        insert_child_above(child, sibling) {
            if (child._parent)
                child._parent.remove_child(child);
            child._parent = this;
            const idx = this._children.indexOf(sibling);
            if (idx >= 0)
                this._children.splice(idx + 1, 0, child);
            else
                this._children.push(child);
            this.emit('child-added', child);
        }

        set_child_above_sibling(child, sibling) {
            const cIdx = this._children.indexOf(child);
            if (cIdx < 0)
                return;
            this._children.splice(cIdx, 1);
            const sIdx = this._children.indexOf(sibling);
            if (sIdx >= 0)
                this._children.splice(sIdx + 1, 0, child);
            else
                this._children.push(child);
        }

        remove_child(child) {
            const idx = this._children.indexOf(child);
            if (idx >= 0) {
                this._children.splice(idx, 1);
                child._parent = null;
            }
        }

        get_children() {
            return [...this._children];
        }

        get_parent() {
            return this._parent;
        }

        set_position(x, y) {
            this.x = x;
            this.y = y;
        }

        set_size(w, h) {
            this.width = w;
            this.height = h;
        }

        get_width() {
            return this.width;
        }

        transform_stage_point(stageX, stageY) {
            return [true, stageX - 100, stageY - 50];
        }

        destroy() {
            for (const c of [...this._children])
                c.destroy();
            this._children = [];
            this.destroyed = true;
            allActors.delete(this);
        }
    }

    class FakeLabel extends FakeActor {
        constructor(props = {}) {
            super(props);
            this.clutter_text = {ellipsize: 0};
        }
    }

    const screenShieldGroup = new FakeActor({name: 'screenShieldGroup'});
    const panelBox = new FakeActor({name: 'panelBox'});
    const uiGroup = new FakeActor({name: 'uiGroup'});
    uiGroup.add_child(screenShieldGroup);
    uiGroup.add_child(panelBox);

    const sessionMode = makeFakeSignalTarget({isLocked});
    const screenShield = hasScreenShield ? makeFakeSignalTarget({locked: isLocked}) : null;
    const layoutManager = makeFakeSignalTarget({
        uiGroup,
        screenShieldGroup,
        panelBox,
        primaryMonitor: monitor,
    });

    const St = {
        Widget: class extends FakeActor {},
        BoxLayout: class extends FakeActor {},
        Button: class extends FakeActor {},
        Icon: class extends FakeActor {},
        Label: FakeLabel,
    };

    const Clutter = {
        BinLayout: class {},
        Orientation: {HORIZONTAL: 0, VERTICAL: 1},
        ActorAlign: {FILL: 0, START: 1, CENTER: 2, END: 3},
        EVENT_PROPAGATE: false,
        EVENT_STOP: true,
    };

    const Pango = {EllipsizeMode: {END: 3}};

    const GLib = {
        PRIORITY_DEFAULT: 0,
        SOURCE_REMOVE: false,
        SOURCE_CONTINUE: true,
        FileTest: {IS_REGULAR: 1},
        file_test: path => existingFiles.has(path),
        get_monotonic_time: () => currentMonotonicUs,
        timeout_add(_prio, ms, cb) {
            const id = nextTimerId++;
            timers.set(id, {ms, cb});
            return id;
        },
        source_remove(id) {
            return timers.delete(id);
        },
    };

    class FakeFile {
        constructor(path) {
            this.path = path;
        }

        query_exists() {
            return existingFiles.has(this.path);
        }
    }

    class FakeFileIcon {
        constructor({file}) {
            this.file = file;
        }
    }

    const Gio = {
        File: {new_for_path: path => new FakeFile(path)},
        FileIcon: FakeFileIcon,
    };

    const settingsState = {
        'lockscreen-enabled': true,
        'lockscreen-controls': true,
    };
    const settings = makeFakeSignalTarget({
        get_boolean: key => settingsState[key],
        setBoolean(key, val) {
            settingsState[key] = val;
            this.emit(`changed::${key}`);
        },
    });

    function findActorByName(name, root = uiGroup) {
        if (root.name === name)
            return root;
        for (const c of root._children) {
            const hit = findActorByName(name, c);
            if (hit)
                return hit;
        }
        return null;
    }

    return {
        shell: {
            Main: {sessionMode, screenShield, layoutManager},
            Clutter,
            GLib,
            Gio,
            Pango,
            St,
        },
        settings,
        uiGroup,
        screenShieldGroup,
        panelBox,
        sessionMode,
        screenShield,
        layoutManager,
        timers,
        existingFiles,
        findActorByName,
        activeActorCount: () => allActors.size,
        advanceMonotonicMs(deltaMs) {
            currentMonotonicUs += deltaMs * 1000;
        },
        fireTimers() {
            for (const [id, entry] of [...timers.entries()]) {
                const keep = entry.cb();
                if (!keep)
                    timers.delete(id);
            }
        },
        setLocked(locked) {
            sessionMode.isLocked = locked;
            if (screenShield)
                screenShield.locked = locked;
            sessionMode.emit('updated');
            screenShield?.emit('active-changed');
        },
    };
}

test('module exports match contract and contain no top-level gi/resource or clipboard references', () => {
    assert.equal(PREFIX, 'lockscreen');
    assert.deepEqual(WATCHES, ['media', 'calendar']);
    assert.deepEqual(COLLAPSED_SIZE, {w: 290, h: 43});
    assert.deepEqual(EXPANDED_SIZE, {w: 456, h: 196});

    const src = readFileSync(new URL('../../extension/features/lockscreen.js', import.meta.url), 'utf8');
    assert.equal(/^\s*import\s+.*['"](?:gi:\/\/|resource:\/\/\/)/m.test(src), false);
    assert.equal(/Clipboard|SELECTION_CLIPBOARD|Meta\.Selection/.test(src), false);
});

test('normalizeMediaState handles null, stopped, defaults, and full payload', () => {
    assert.equal(normalizeMediaState(null), null);
    assert.equal(normalizeMediaState({t: 'other'}), null);
    assert.equal(normalizeMediaState({t: 'media.state', player: null}), null);
    assert.equal(normalizeMediaState({t: 'media.state', player: 'mpv', status: 'stopped'}), null);

    const normalized = normalizeMediaState({
        t: 'media.state',
        player: 'spotify',
        status: 'playing',
        title: '',
        artist: null,
        art: '',
        length_ms: 0,
        position_ms: -5,
        at_ms: 42,
        rate: 0,
        can: {play: 1, pause: 0, next: true, seek: true},
    });
    assert.deepEqual(normalized, {
        player: 'spotify',
        status: 'playing',
        title: 'Không rõ tên bài',
        artist: '',
        album: '',
        art: null,
        lengthMs: null,
        positionMs: 0,
        atMs: 42,
        rate: 1.0,
        can: {play: true, pause: false, next: true, prev: false, seek: true, shuffle: false},
        shuffle: false,
    });
});

test('extrapolatePositionMs clamps properly for playing, paused, and unknown duration', () => {
    assert.equal(extrapolatePositionMs(null, 1000), 0);

    const playing = normalizeMediaState(makePlayingMsg({
        position_ms: 10_000,
        at_ms: 1000,
        rate: 1.5,
        length_ms: 20_000,
    }));
    assert.equal(extrapolatePositionMs(playing, 3000), 13_000);
    assert.equal(extrapolatePositionMs(playing, 50_000), 20_000);
    assert.equal(extrapolatePositionMs(playing, 500), 10_000);

    const paused = normalizeMediaState(makePlayingMsg({
        status: 'paused',
        position_ms: 12_000,
        at_ms: 1000,
        length_ms: 20_000,
    }));
    assert.equal(extrapolatePositionMs(paused, 90_000), 12_000);

    const unknownLen = normalizeMediaState(makePlayingMsg({
        position_ms: 5000,
        at_ms: 1000,
        rate: 1.0,
        length_ms: null,
    }));
    assert.equal(extrapolatePositionMs(unknownLen, 3500), 7500);
});

test('formatDurationMs formats mm:ss, h:mm:ss, and invalid values safely', () => {
    assert.equal(formatDurationMs(-100), '0:00');
    assert.equal(formatDurationMs(Number.NaN), '0:00');
    assert.equal(formatDurationMs(0), '0:00');
    assert.equal(formatDurationMs(65_000), '1:05');
    assert.equal(formatDurationMs(3_600_000), '1:00:00');
    assert.equal(formatDurationMs(3_661_999), '1:01:01');
});

test('computeLockViewState and computeTopCenterPosition return exact geometry and flags', () => {
    const playing = normalizeMediaState(makePlayingMsg());
    const paused = normalizeMediaState(makePlayingMsg({status: 'paused'}));

    assert.deepEqual(
        computeLockViewState({isLocked: false, enabled: true, media: playing, expanded: true}),
        {visible: false, mode: 'hidden', width: 0, height: 0, shouldTickProgress: false, showControls: false},
    );
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: false, media: playing, expanded: true}),
        {visible: false, mode: 'hidden', width: 0, height: 0, shouldTickProgress: false, showControls: false},
    );
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, media: null, expanded: true}),
        {visible: false, mode: 'hidden', width: 0, height: 0, shouldTickProgress: false, showControls: false},
    );
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, media: playing, expanded: false}),
        {visible: true, mode: 'collapsed', width: 290, height: 43, shouldTickProgress: false, showControls: false},
    );
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, controlsEnabled: true, media: playing, expanded: true}),
        {visible: true, mode: 'expanded', width: 456, height: 196, shouldTickProgress: true, showControls: true},
    );
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, controlsEnabled: false, media: paused, expanded: true}),
        {visible: true, mode: 'expanded', width: 456, height: 196, shouldTickProgress: false, showControls: false},
    );

    assert.deepEqual(computeTopCenterPosition(null, 290), {x: 0, y: 0});
    assert.deepEqual(computeTopCenterPosition({x: 0, y: 0, width: 1280}, 290), {x: 495, y: 0});
    assert.deepEqual(computeTopCenterPosition({x: 1920, y: 10, width: 2560}, 456), {x: 2972, y: 10});
});

test('layer stacking, expand/collapse, timer lifecycle, seek, controls, and unlock reset', () => {
    const env = createFakeShell({monitor: {x: 100, y: 20, width: 1280, height: 720}});
    const sent = [];
    const logs = [];
    const log = {
        debug: m => logs.push({level: 'debug', m}),
        info: m => logs.push({level: 'info', m}),
        warn: m => logs.push({level: 'warn', m}),
        error: m => logs.push({level: 'error', m}),
    };

    const feat = create({
        send: msg => sent.push(msg),
        log,
        settings: env.settings,
        shell: env.shell,
    });

    const layer = env.findActorByName('nusaLockscreenLayer');
    assert.ok(layer);
    const children = env.uiGroup.get_children();
    assert.ok(children.indexOf(layer) > children.indexOf(env.screenShieldGroup));
    assert.ok(children.indexOf(layer) > children.indexOf(env.panelBox));

    // Re-stack guard: if screenShieldGroup or panelBox is pushed/re-added above layer, child-added restores order.
    env.uiGroup.set_child_above_sibling(env.screenShieldGroup, layer);
    env.uiGroup.emit('child-added', env.screenShieldGroup);
    const restackedAfterShield = env.uiGroup.get_children();
    assert.ok(restackedAfterShield.indexOf(layer) > restackedAfterShield.indexOf(env.screenShieldGroup));
    assert.ok(restackedAfterShield.indexOf(layer) > restackedAfterShield.indexOf(env.panelBox));

    env.uiGroup.remove_child(env.panelBox);
    env.uiGroup.add_child(env.panelBox);
    const restackedAfterPanel = env.uiGroup.get_children();
    assert.ok(restackedAfterPanel.indexOf(layer) > restackedAfterPanel.indexOf(env.panelBox));
    assert.ok(restackedAfterPanel.indexOf(layer) > restackedAfterPanel.indexOf(env.screenShieldGroup));

    // Receive media while unlocked: remains hidden and 0 timers.
    feat.onMessage(makePlayingMsg());
    assert.deepEqual(feat.debugState(), {
        visible: false,
        mode: 'hidden',
        hasTimer: false,
        hasMedia: true,
        isLocked: false,
        expanded: false,
        width: 0,
        height: 0,
    });
    assert.equal(env.timers.size, 0);

    // Lock screen: shows collapsed pill centered at top edge.
    env.setLocked(true);
    assert.deepEqual(feat.debugState(), {
        visible: true,
        mode: 'collapsed',
        hasTimer: false,
        hasMedia: true,
        isLocked: true,
        expanded: false,
        width: 290,
        height: 43,
    });
    assert.equal(layer.x, 100 + Math.round((1280 - 290) / 2));
    assert.equal(layer.y, 20);
    assert.equal(env.timers.size, 0);

    // Click collapsed card -> expands and starts 1 progress timer.
    const collapsedCard = env.findActorByName('nusaLockscreenCollapsed');
    collapsedCard.emit('clicked');
    assert.deepEqual(feat.debugState(), {
        visible: true,
        mode: 'expanded',
        hasTimer: true,
        hasMedia: true,
        isLocked: true,
        expanded: true,
        width: 456,
        height: 196,
    });
    assert.equal(layer.x, 100 + Math.round((1280 - 456) / 2));
    assert.equal(env.timers.size, 1);

    // Timer tick extrapolates progress without spawning extra timers.
    const track = env.findActorByName('nusaLockscreenTrack');
    track.width = 400;
    env.advanceMonotonicMs(5000);
    env.fireTimers();
    assert.equal(env.timers.size, 1);

    // Seek click at stageX=300 -> localX=200 -> ratio=0.5 -> seek 100_000 ms.
    const handled = track.emit('button-press-event', {
        get_button: () => 1,
        get_coords: () => [300, 60],
    });
    assert.equal(handled, true);
    assert.deepEqual(sent.at(-1), {t: 'media.control', action: 'seek', ms: 100_000});

    // Control buttons dispatch media.control.
    env.findActorByName('nusaLockscreenPrevBtn').emit('clicked');
    env.findActorByName('nusaLockscreenPlayPauseBtn').emit('clicked');
    env.findActorByName('nusaLockscreenNextBtn').emit('clicked');
    assert.deepEqual(sent.slice(-3), [
        {t: 'media.control', action: 'prev'},
        {t: 'media.control', action: 'play_pause'},
        {t: 'media.control', action: 'next'},
    ]);

    // Pause stops progress timer immediately.
    feat.onMessage(makePlayingMsg({status: 'paused'}));
    assert.equal(feat.debugState().hasTimer, false);
    assert.equal(env.timers.size, 0);

    // Resume restarts timer.
    feat.onMessage(makePlayingMsg({status: 'playing'}));
    assert.equal(feat.debugState().hasTimer, true);
    assert.equal(env.timers.size, 1);

    // Collapse button returns to collapsed and stops timer.
    env.findActorByName('nusaLockscreenCollapseBtn').emit('clicked');
    assert.equal(feat.debugState().mode, 'collapsed');
    assert.equal(env.timers.size, 0);

    // Expand again, then unlock -> resets expanded=false, hides layer, clears timer.
    collapsedCard.emit('clicked');
    assert.equal(feat.debugState().expanded, true);
    assert.equal(env.timers.size, 1);
    env.setLocked(false);
    assert.deepEqual(feat.debugState(), {
        visible: false,
        mode: 'hidden',
        hasTimer: false,
        hasMedia: true,
        isLocked: false,
        expanded: false,
        width: 0,
        height: 0,
    });
    assert.equal(env.timers.size, 0);

    // Privacy: title/artist never logged anywhere above debug (nor even at debug here).
    for (const entry of logs) {
        assert.equal(entry.m.includes('Secret Song Title'), false);
        assert.equal(entry.m.includes('Private Artist Name'), false);
        assert.notEqual(entry.level, 'error');
        assert.equal(/error|failed/i.test(entry.m), false);
    }

    feat.destroy();
});

test('handles missing cover art, null length_ms, disabled controls, missing primaryMonitor/screenShield, and onClientReady', () => {
    const env = createFakeShell({
        monitor: {x: 0, y: 0, width: 1280, height: 800},
        hasScreenShield: false,
        isLocked: true,
        existingFiles: new Set(),
    });
    const sent = [];
    const feat = create({
        send: msg => sent.push(msg),
        settings: env.settings,
        shell: env.shell,
    });

    feat.onMessage(makePlayingMsg({
        art: '/tmp/evicted-art.png',
        length_ms: null,
        can: {play: true, pause: true, next: false, prev: false, seek: false, shuffle: false},
    }));
    env.findActorByName('nusaLockscreenCollapsed').emit('clicked');

    const track = env.findActorByName('nusaLockscreenTrack');
    track.width = 400;
    const seekResult = track.emit('button-press-event', {
        get_button: () => 1,
        get_coords: () => [200, 50],
    });
    assert.equal(seekResult, false);
    assert.equal(sent.length, 0);

    // Disabled prev/next are dimmed and non-dispatching.
    const prevBtn = env.findActorByName('nusaLockscreenPrevBtn');
    const nextBtn = env.findActorByName('nusaLockscreenNextBtn');
    assert.equal(prevBtn.reactive, false);
    assert.ok(prevBtn.opacity < 255);
    prevBtn.emit('clicked');
    nextBtn.emit('clicked');
    assert.equal(sent.length, 0);

    // lockscreen-controls=false dims and blocks play_pause too.
    env.settings.setBoolean('lockscreen-controls', false);
    const playPauseBtn = env.findActorByName('nusaLockscreenPlayPauseBtn');
    assert.equal(playPauseBtn.reactive, false);
    playPauseBtn.emit('clicked');
    assert.equal(sent.length, 0);

    // Missing primaryMonitor hides layer and stops timer without throwing.
    env.layoutManager.primaryMonitor = null;
    env.layoutManager.emit('monitors-changed');
    assert.equal(feat.debugState().visible, false);
    assert.equal(feat.debugState().hasTimer, false);

    // Restore monitor, then lockscreen-enabled=false hides layer.
    env.layoutManager.primaryMonitor = {x: 0, y: 0, width: 1280, height: 800};
    env.layoutManager.emit('monitors-changed');
    assert.equal(feat.debugState().visible, true);

    env.settings.setBoolean('lockscreen-enabled', false);
    assert.equal(feat.debugState().visible, false);

    env.settings.setBoolean('lockscreen-enabled', true);
    assert.equal(feat.debugState().visible, true);

    // onClientReady clears media, resets expanded, stops timer, hides layer.
    feat.onClientReady();
    assert.deepEqual(feat.debugState(), {
        visible: false,
        mode: 'hidden',
        hasTimer: false,
        hasMedia: false,
        isLocked: true,
        expanded: false,
        width: 0,
        height: 0,
    });

    feat.destroy();
    // Safe debugState after destroy.
    assert.deepEqual(feat.debugState(), {
        visible: false,
        mode: 'hidden',
        hasTimer: false,
        hasMedia: false,
        isLocked: false,
        expanded: false,
        width: 0,
        height: 0,
    });
});

test('debugState is safe before async init resolves and destroy cancels pending async init', async () => {
    const feat = create({shell: null});
    assert.deepEqual(feat.debugState(), {
        visible: false,
        mode: 'hidden',
        hasTimer: false,
        hasMedia: false,
        isLocked: false,
        expanded: false,
        width: 0,
        height: 0,
    });
    feat.destroy();
    await Promise.resolve();
    assert.equal(feat.debugState().visible, false);
});

test('20 enable/disable cycles leak zero timers, signals, or actors', () => {
    const env = createFakeShell({isLocked: true});
    const baselineActors = env.activeActorCount();

    for (let i = 0; i < 20; i++) {
        const feat = create({
            settings: env.settings,
            shell: env.shell,
        });
        feat.onMessage(makePlayingMsg());
        env.findActorByName('nusaLockscreenCollapsed').emit('clicked');
        assert.equal(env.timers.size, 1);
        feat.destroy();
        assert.equal(env.timers.size, 0);
        assert.equal(env.settings.listenerCount(), 0);
        assert.equal(env.sessionMode.listenerCount(), 0);
        assert.equal(env.screenShield.listenerCount(), 0);
        assert.equal(env.layoutManager.listenerCount(), 0);
        assert.equal(env.uiGroup.listenerCount(), 0);
        assert.equal(env.activeActorCount(), baselineActors);
        assert.equal(env.uiGroup.get_children().length, 2);
    }
});

test('normalizeTimerState, extrapolateTimerRemainingMs, and computeLockViewState handle Pomodoro timer cleanly', () => {
    assert.equal(normalizeTimerState(null), null);
    assert.equal(normalizeTimerState({t: 'other'}), null);
    assert.equal(normalizeTimerState({t: 'calendar.timer_state', phase: 'idle', mode: 'focus'}), null);

    const running = normalizeTimerState({
        t: 'calendar.timer_state',
        phase: 'running',
        mode: 'focus',
        total_ms: 1_500_000,
        remaining_ms: 1_200_000,
        at_ms: 100_000,
    });
    assert.deepEqual(running, {
        phase: 'running',
        mode: 'focus',
        totalMs: 1_500_000,
        remainingMs: 1_200_000,
        atMs: 100_000,
    });
    assert.equal(extrapolateTimerRemainingMs(running, 105_000), 1_195_000);
    assert.equal(extrapolateTimerRemainingMs(running, 2_000_000), 0);
    assert.equal(extrapolateTimerRemainingMs(running, 90_000), 1_200_000);

    const paused = normalizeTimerState({
        t: 'calendar.timer_state',
        phase: 'paused',
        mode: 'break',
        total_ms: 300_000,
        remaining_ms: 180_000,
        at_ms: 100_000,
    });
    assert.equal(extrapolateTimerRemainingMs(paused, 999_000), 180_000);
    assert.equal(extrapolateTimerRemainingMs(null, 1000), 0);

    // Timer chạy khiến shouldTickProgress = true ngay cả khi collapsed!
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, media: null, timer: running, expanded: false}),
        {visible: true, mode: 'collapsed', width: 290, height: 43, shouldTickProgress: true, showControls: false},
    );
    // Timer tạm dừng không cần timer 1000 ms.
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, media: null, timer: paused, expanded: true}),
        {
            visible: true,
            mode: 'expanded',
            width: EXPANDED_TIMER_ONLY_SIZE.w,
            height: EXPANDED_TIMER_ONLY_SIZE.h,
            shouldTickProgress: false,
            showControls: true,
        },
    );
    // Có cả media lẫn timer ở expanded -> mở rộng thêm chiều cao cho hàng timer.
    const playing = normalizeMediaState(makePlayingMsg());
    assert.deepEqual(
        computeLockViewState({isLocked: true, enabled: true, media: playing, timer: running, expanded: true}),
        {
            visible: true,
            mode: 'expanded',
            width: EXPANDED_WITH_TIMER_SIZE.w,
            height: EXPANDED_WITH_TIMER_SIZE.h,
            shouldTickProgress: true,
            showControls: true,
        },
    );
});

test('Pomodoro timer renders on collapsed and expanded lockscreen, dispatches calendar.timer_cmd, and stops cleanly on idle/done', () => {
    const env = createFakeShell({isLocked: true, monotonicUs: 50_000_000});
    const sent = [];
    const feat = create({
        send: msg => sent.push(msg),
        settings: env.settings,
        shell: env.shell,
    });

    // Nhận timer running -> hiện collapsed với 1 timer 1000 ms.
    feat.onMessage({
        t: 'calendar.timer_state',
        phase: 'running',
        mode: 'focus',
        total_ms: 1_500_000,
        remaining_ms: 1_500_000,
        at_ms: 50_000,
    });
    assert.equal(feat.debugState().visible, true);
    assert.equal(feat.debugState().mode, 'collapsed');
    assert.equal(feat.debugState().hasTimer, true);
    assert.equal(feat.timerDebugState().hasPomodoro, true);
    assert.equal(feat.timerDebugState().clockText, '25:00');
    assert.equal(env.timers.size, 1);

    // Sau 5 giây -> đồng hồ trên collapsed cập nhật 24:55.
    env.advanceMonotonicMs(5000);
    env.fireTimers();
    assert.equal(feat.timerDebugState().clockText, '24:55');
    assert.equal(env.findActorByName('nusaLockscreenCollapsedTimer').text, '24:55');

    // Mở rộng thẻ timer -> thấy nút Tạm dừng & Đặt lại và đồng hồ.
    env.findActorByName('nusaLockscreenCollapsed').emit('clicked');
    assert.equal(feat.debugState().mode, 'expanded');
    assert.equal(env.findActorByName('nusaLockscreenTimerRow').visible, true);
    assert.equal(env.findActorByName('nusaLockscreenTimerClock').text, '24:55');

    env.findActorByName('nusaLockscreenTimerToggleBtn').emit('clicked');
    assert.deepEqual(sent.at(-1), {t: 'calendar.timer_cmd', action: 'pause'});

    // Nhận paused -> dừng timer 1000 ms ngay; nút chuyển thành Tiếp tục.
    feat.onMessage({
        t: 'calendar.timer_state',
        phase: 'paused',
        mode: 'focus',
        total_ms: 1_500_000,
        remaining_ms: 1_495_000,
        at_ms: 55_000,
    });
    assert.equal(feat.debugState().hasTimer, false);
    assert.equal(env.timers.size, 0);
    assert.equal(env.findActorByName('nusaLockscreenTimerToggleBtn').label, 'Tiếp tục');

    env.findActorByName('nusaLockscreenTimerToggleBtn').emit('clicked');
    assert.deepEqual(sent.at(-1), {t: 'calendar.timer_cmd', action: 'resume'});

    env.findActorByName('nusaLockscreenTimerResetBtn').emit('clicked');
    assert.deepEqual(sent.at(-1), {t: 'calendar.timer_cmd', action: 'reset'});

    // lockscreen-controls = false khoá nút điều khiển timer.
    const countBefore = sent.length;
    env.settings.setBoolean('lockscreen-controls', false);
    env.findActorByName('nusaLockscreenTimerToggleBtn').emit('clicked');
    env.findActorByName('nusaLockscreenTimerResetBtn').emit('clicked');
    assert.equal(sent.length, countBefore);
    env.settings.setBoolean('lockscreen-controls', true);

    // Kết hợp với media -> timer + media cùng hiện, đóng timer (idle) -> chỉ còn media.
    feat.onMessage(makePlayingMsg({status: 'paused'}));
    assert.equal(feat.debugState().width, EXPANDED_WITH_TIMER_SIZE.w);
    assert.equal(feat.debugState().height, EXPANDED_WITH_TIMER_SIZE.h);

    feat.onMessage({t: 'calendar.timer_done', mode: 'focus', play_sound: true});
    assert.equal(feat.timerDebugState().hasPomodoro, false);
    assert.equal(feat.debugState().width, EXPANDED_SIZE.w);
    assert.equal(feat.debugState().height, EXPANDED_SIZE.h);

    // Xoá media -> ẩn sạch, 0 timer.
    feat.onMessage({t: 'media.state', player: null});
    assert.equal(feat.debugState().visible, false);
    assert.equal(env.timers.size, 0);

    feat.destroy();
    assert.equal(env.timers.size, 0);
});
