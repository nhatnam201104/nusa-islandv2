// Kiểm thử đơn vị cho phần mixer Gvc của `extension/features/system.js` (Mốc 3, T9).
// Chạy trực tiếp bằng `node --test tests/unit/systemAudio.test.mjs`.

import assert from 'node:assert/strict';
import test from 'node:test';

import {
    create,
    createAudioThrottle,
    mapMixerControlToAudioState,
    shouldIncludeStream,
} from '../../extension/features/system.js';

function makeSignalTarget(props = {}) {
    let nextId = 1;
    const listeners = new Map();
    return {
        ...props,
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
        listenerCount() {
            return listeners.size;
        },
    };
}

function makeFakeStream({
    id,
    name,
    description = '',
    volume = 32768,
    muted = false,
    icon = 'audio-card-symbolic',
    eventStream = false,
    virtual = false,
}) {
    const pushCalls = [];
    const muteCalls = [];
    const target = makeSignalTarget({
        volume,
        pushCalls,
        muteCalls,
        get_id: () => id,
        get_name: () => name,
        get_description: () => description,
        get_volume: () => target.volume,
        get_is_muted: () => muted,
        get_icon_name: () => icon,
        is_event_stream: () => eventStream,
        is_virtual: () => virtual,
        push_volume() {
            pushCalls.push(target.volume);
        },
        change_is_muted(next) {
            muted = next;
            muteCalls.push(next);
        },
    });
    return target;
}

function makeFakeControl({
    state = 1,
    volMaxNorm = 65536,
    defaultSink = null,
    sinks = null,
    sinkInputs = [],
    uiDevices = new Map(),
    uiDevicesById = new Map(),
} = {}) {
    let streamsGetterCalled = false;
    const changeOutputCalls = [];
    const setDefaultSinkCalls = [];
    const control = makeSignalTarget({
        state,
        volMaxNorm,
        defaultSink,
        sinks: sinks ?? (defaultSink ? [defaultSink] : []),
        sinkInputs,
        changeOutputCalls,
        setDefaultSinkCalls,
        get streamsGetterCalled() {
            return streamsGetterCalled;
        },
        get_state: () => control.state,
        get_vol_max_norm: () => control.volMaxNorm,
        get_default_sink: () => control.defaultSink,
        get_sinks: () => control.sinks,
        get_sink_inputs: () => control.sinkInputs,
        get_streams: () => {
            streamsGetterCalled = true;
            return [];
        },
        lookup_device_from_stream: stream => uiDevices.get(stream) ?? null,
        lookup_output_id: id => uiDevicesById.get(id) ?? null,
        change_output: uiDev => {
            changeOutputCalls.push(uiDev);
        },
        set_default_sink: sink => {
            setDefaultSinkCalls.push(sink);
        },
        lookup_stream_id: id => {
            const sink = control.sinks.find(s => s?.get_id?.() === id);
            if (sink)
                return sink;
            if (control.defaultSink?.get_id() === id)
                return control.defaultSink;
            return control.sinkInputs.find(s => s.get_id() === id) ?? null;
        },
    });
    return control;
}

function makeManualScheduler() {
    let nextId = 1;
    const tasks = new Map();
    return {
        tasks,
        scheduler: {
            schedule(cb) {
                const id = nextId++;
                tasks.set(id, cb);
                return id;
            },
            cancel(id) {
                tasks.delete(id);
            },
        },
        runAll() {
            const entries = [...tasks.entries()];
            tasks.clear();
            for (const [, cb] of entries)
                cb();
        },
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

test('shouldIncludeStream filters out event streams, virtual streams, and null', () => {
    assert.equal(shouldIncludeStream(null), false);
    assert.equal(shouldIncludeStream(makeFakeStream({id: 1, name: 'bell', eventStream: true})), false);
    assert.equal(shouldIncludeStream(makeFakeStream({id: 2, name: 'loop', virtual: true})), false);
    assert.equal(shouldIncludeStream(makeFakeStream({id: 3, name: 'Firefox'})), true);
});

test('mapMixerControlToAudioState uses get_sink_inputs(), guards volMaxNorm <= 0, and preserves order', () => {
    assert.equal(mapMixerControlToAudioState(null), null);
    assert.equal(mapMixerControlToAudioState(makeFakeControl({state: 2})), null);

    const sink = makeFakeStream({id: 1, name: 'alsa_output', description: 'Built-in Speakers', volume: 65536});
    const app1 = makeFakeStream({id: 10, name: 'Firefox', volume: 32768, icon: 'firefox'});
    const app2 = makeFakeStream({id: 11, name: 'Spotify', volume: 98304, icon: 'spotify'});
    const app3 = makeFakeStream({id: 12, name: 'VLC', volume: 131072, icon: 'vlc'});
    const ev = makeFakeStream({id: 13, name: 'System Sound', eventStream: true});
    const virt = makeFakeStream({id: 14, name: 'Virtual Echo', virtual: true});

    const control = makeFakeControl({
        state: 1,
        volMaxNorm: 65536,
        defaultSink: sink,
        sinkInputs: [app1, ev, app2, virt, app3],
    });

    const mapped = mapMixerControlToAudioState(control);
    assert.equal(control.streamsGetterCalled, false);
    assert.deepEqual(mapped, {
        master: {
            id: 1,
            name: 'Built-in Speakers',
            volume: 1.0,
            muted: false,
            icon: 'audio-card-symbolic',
        },
        apps: [
            {id: 10, name: 'Firefox', volume: 0.5, muted: false, icon: 'firefox'},
            {id: 11, name: 'Spotify', volume: 1.5, muted: false, icon: 'spotify'},
            {id: 12, name: 'VLC', volume: 1.5, muted: false, icon: 'vlc'},
        ],
        outputs: [
            {
                id: 1,
                name: 'Built-in Speakers',
                origin: null,
                icon: 'audio-card-symbolic',
                active: true,
            },
        ],
    });

    // Guard volMaxNorm <= 0 -> volume an toàn bằng 0, không NaN/Infinity.
    control.volMaxNorm = 0;
    const zeroMax = mapMixerControlToAudioState(control);
    assert.equal(zeroMax.master.volume, 0);
    assert.ok(zeroMax.apps.every(a => a.volume === 0));
});

test('createAudioThrottle coalesces rapid triggers and supports cancel()', () => {
    const manual = makeManualScheduler();
    let count = 0;
    const throttle = createAudioThrottle(() => count++, 20, manual.scheduler);

    throttle.trigger();
    throttle.trigger();
    throttle.trigger();
    assert.equal(manual.tasks.size, 1);
    manual.runAll();
    assert.equal(count, 1);

    throttle.trigger();
    throttle.cancel();
    assert.equal(manual.tasks.size, 0);
    manual.runAll();
    assert.equal(count, 1);
});

test('mixer wiring emits initial state, coalesces updates, resyncs onClientReady, executes commands, and cleans up', () => {
    const sink = makeFakeStream({id: 1, name: 'sink0', description: 'PrivateSpeaker', volume: 32768});
    const firefox = makeFakeStream({id: 10, name: 'SecretAppFirefox', volume: 32768, icon: 'firefox'});
    const control = makeFakeControl({state: 1, volMaxNorm: 65536, defaultSink: sink, sinkInputs: [firefox]});
    const manual = makeManualScheduler();
    const sent = [];
    const {entries, log} = makeLog();

    const feat = create({
        send: m => sent.push(m),
        log,
        settings: null,
        shell: {
            Main: {
                osdWindowManager: null,
                overview: makeSignalTarget({visible: false}),
                layoutManager: makeSignalTarget({primaryIndex: 0, primaryMonitor: {inFullscreen: false}}),
            },
            mixerControl: control,
            scheduler: manual.scheduler,
        },
    });

    // Gửi trạng thái ban đầu ngay khi control READY.
    assert.equal(sent.length, 1);
    assert.equal(sent[0].t, 'system.audio_state');
    assert.equal(sent[0].apps.length, 1);

    // Gom nhiều sự kiện dồn dập thành 1 tin.
    firefox.volume = 49152;
    firefox.emit('notify::volume');
    sink.emit('notify::volume');
    control.emit('stream-changed', 10);
    assert.equal(manual.tasks.size, 1);
    manual.runAll();
    assert.equal(sent.length, 2);
    assert.equal(sent[1].apps[0].volume, 0.75);

    // onClientReady() gửi lại ngay lập tức.
    feat.onClientReady();
    assert.equal(sent.length, 3);

    // Thực thi đủ 4 lệnh system.audio_cmd.
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_volume', volume: 0.4});
    assert.equal(sink.pushCalls.at(-1), 0.4 * 65536);

    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_mute', muted: true});
    assert.equal(sink.muteCalls.at(-1), true);

    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_stream_volume', id: 10, volume: 0.25});
    assert.equal(firefox.pushCalls.at(-1), 0.25 * 65536);

    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_stream_mute', id: 10, muted: true});
    assert.equal(firefox.muteCalls.at(-1), true);

    // Khi stream bị gỡ: dọn listener trên stream đó.
    control.sinkInputs = [];
    control.emit('stream-removed', 10);
    assert.equal(firefox.listenerCount(), 0);
    manual.runAll();
    assert.equal(sent.length, 4);
    assert.equal(sent[3].apps.length, 0);

    // Kiểm tra quyền riêng tư: tên app/loa không bao giờ lọt ra mức info/warn/error.
    const nonDebugLogs = entries.filter(([level]) => level !== 'debug').map(([, m]) => m).join('\n');
    assert.equal(nonDebugLogs.includes('SecretAppFirefox'), false);
    assert.equal(nonDebugLogs.includes('PrivateSpeaker'), false);

    // destroy() gỡ toàn bộ signal & timer.
    firefox.emit('notify::volume');
    sink.emit('notify::volume');
    feat.destroy();
    assert.equal(manual.tasks.size, 0);
    assert.equal(control.listenerCount(), 0);
    assert.equal(sink.listenerCount(), 0);

    // Lệnh sau destroy() bị bỏ qua hoàn toàn.
    const prevPushCount = sink.pushCalls.length;
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_volume', volume: 0.9});
    feat.onClientReady();
    assert.equal(sink.pushCalls.length, prevPushCount);
    assert.equal(sent.length, 4);
});

test('Gvc null defaultSink and volMaxNorm=0 guard onMessage and audio_state without PII logs', () => {
    const app = makeFakeStream({id: 22, name: 'PrivateBrowserTitle', volume: 32768, icon: 'browser'});
    const control = makeFakeControl({state: 1, volMaxNorm: 0, defaultSink: null, sinkInputs: [app]});
    const manual = makeManualScheduler();
    const sent = [];
    const {entries, log} = makeLog();

    const feat = create({
        send: m => sent.push(m),
        log,
        settings: null,
        shell: {
            Main: {
                osdWindowManager: null,
                overview: makeSignalTarget({visible: false}),
                layoutManager: makeSignalTarget({primaryIndex: 0, primaryMonitor: {inFullscreen: false}}),
            },
            mixerControl: control,
            scheduler: manual.scheduler,
        },
    });

    assert.equal(sent.length, 1);
    assert.equal(sent[0].master, null);
    assert.equal(sent[0].apps.length, 1);
    assert.equal(sent[0].apps[0].volume, 0);

    // volMaxNorm=0 và defaultSink=null phải bỏ qua lệnh set_volume / set_stream_volume / set_mute an toàn.
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_volume', volume: 0.6});
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_mute', muted: true});
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_stream_volume', id: 22, volume: 0.7});
    assert.equal(app.pushCalls.length, 0);

    // set_stream_mute vẫn hoạt động bình thường khi volMaxNorm=0.
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_stream_mute', id: 22, muted: true});
    assert.deepEqual(app.muteCalls, [true]);

    const nonDebugLogs = entries.filter(([lvl]) => lvl !== 'debug').map(([, m]) => m).join('\n');
    assert.equal(nonDebugLogs.includes('PrivateBrowserTitle'), false);

    feat.destroy();
});

test('shouldIncludeStream and mapMixerControlToAudioState handle GJS boolean properties on Gvc.MixerStream', () => {
    const makePropStream = ({id, name, isEvent = false, isVirtual = false}) => ({
        get_id: () => id,
        get_name: () => name,
        get_description: () => name,
        get_volume: () => 32768,
        get_is_muted: () => false,
        get_icon_name: () => 'audio-card-symbolic',
        is_event_stream: isEvent,
        is_virtual: isVirtual,
    });

    const normal = makePropStream({id: 101, name: 'Chrome'});
    const ev = makePropStream({id: 102, name: 'libcanberra', isEvent: true});
    const virt = makePropStream({id: 103, name: 'Loopback', isVirtual: true});

    assert.equal(shouldIncludeStream(normal), true);
    assert.equal(shouldIncludeStream(ev), false);
    assert.equal(shouldIncludeStream(virt), false);

    const control = makeFakeControl({
        state: 1,
        volMaxNorm: 65536,
        defaultSink: makePropStream({id: 1, name: 'Speaker'}),
        sinkInputs: [normal, ev, virt],
    });
    const mapped = mapMixerControlToAudioState(control);
    assert.equal(mapped.apps.length, 1);
    assert.equal(mapped.apps[0].name, 'Chrome');
});

test('mapMixerControlToAudioState maps outputs via get_sinks() + lookup_device_from_stream() and deduplicates by id', () => {
    const speakers = makeFakeStream({id: 1, name: 'alsa_spk', description: 'Speakers', icon: 'audio-card-symbolic'});
    const headphones = makeFakeStream({id: 2, name: 'bluez_hp', description: 'Headphones', icon: 'audio-headset'});
    const dupHeadphones = makeFakeStream({id: 20, name: 'dup', description: 'Dup', icon: 'audio-card'});

    const ui1 = {
        get_id: () => 101,
        get_description: () => 'Built-in Speakers',
        get_origin: () => 'Intel Audio',
        get_icon_name: () => 'audio-speakers-symbolic',
    };
    const ui2 = {
        get_id: () => 202,
        get_description: () => 'Headphones',
        get_origin: () => 'Sony WH-1000XM5',
        get_icon_name: () => '',
    };
    const uiDup = {
        get_id: () => 202,
        get_description: () => 'Duplicate',
        get_origin: () => 'DupOrigin',
        get_icon_name: () => 'audio-card',
    };

    const control = makeFakeControl({
        state: 1,
        volMaxNorm: 65536,
        defaultSink: headphones,
        sinks: [speakers, headphones, dupHeadphones],
        uiDevices: new Map([
            [speakers, ui1],
            [headphones, ui2],
            [dupHeadphones, uiDup],
        ]),
    });

    const mapped = mapMixerControlToAudioState(control);
    assert.deepEqual(mapped.outputs, [
        {
            id: 101,
            name: 'Built-in Speakers',
            origin: 'Intel Audio',
            icon: 'audio-speakers-symbolic',
            active: false,
        },
        {
            id: 202,
            name: 'Headphones',
            origin: 'Sony WH-1000XM5',
            icon: 'audio-headset',
            active: true,
        },
    ]);
});

test('output signals trigger audio_state updates and set_output prefers change_output() then falls back to set_default_sink()', () => {
    const sink1 = makeFakeStream({id: 1, name: 'sink1', description: 'PrivateBuiltInSpeaker'});
    const sink2 = makeFakeStream({id: 2, name: 'sink2', description: 'PrivateBtHeadphones'});
    const ui1 = {
        get_id: () => 501,
        get_description: () => 'PrivateBuiltInSpeaker',
        get_origin: () => 'SecretLaptop',
        get_icon_name: () => 'audio-speakers-symbolic',
    };
    const ui2 = {
        get_id: () => 502,
        get_description: () => 'Headphones',
        get_origin: () => 'SecretEarbuds',
        get_icon_name: () => 'audio-headphones-symbolic',
    };

    const control = makeFakeControl({
        state: 1,
        volMaxNorm: 65536,
        defaultSink: sink1,
        sinks: [sink1, sink2],
        uiDevices: new Map([[sink1, ui1], [sink2, ui2]]),
        uiDevicesById: new Map([[501, ui1], [502, ui2]]),
    });
    const manual = makeManualScheduler();
    const sent = [];
    const {entries, log} = makeLog();

    const feat = create({
        send: m => sent.push(m),
        log,
        settings: null,
        shell: {
            Main: {
                osdWindowManager: null,
                overview: makeSignalTarget({visible: false}),
                layoutManager: makeSignalTarget({primaryIndex: 0, primaryMonitor: {inFullscreen: false}}),
            },
            mixerControl: control,
            scheduler: manual.scheduler,
        },
    });

    assert.equal(sent.length, 1);
    assert.equal(sent[0].outputs.length, 2);

    // 3 tín hiệu output mới đều phải gom qua throttle để phát lại audio_state khi payload đổi.
    control.defaultSink = sink2;
    control.emit('active-output-update', 502);
    assert.equal(manual.tasks.size, 1);
    manual.runAll();
    assert.equal(sent.length, 2);
    assert.equal(sent[1].outputs[1].active, true);

    const sink3 = makeFakeStream({id: 3, name: 'sink3', description: 'SecretMonitorHdmi'});
    control.sinks = [sink1, sink2, sink3];
    control.emit('output-added', 3);
    manual.runAll();
    assert.equal(sent.length, 3);
    assert.equal(sent[2].outputs.length, 3);

    control.sinks = [sink1, sink2];
    control.emit('output-removed', 3);
    manual.runAll();
    assert.equal(sent.length, 4);
    assert.equal(sent[3].outputs.length, 2);

    // set_output với id tìm thấy qua lookup_output_id → gọi change_output(uiDev).
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_output', id: 502});
    assert.deepEqual(control.changeOutputCalls, [ui2]);
    assert.equal(control.setDefaultSinkCalls.length, 0);

    // set_output khi lookup_output_id trả null → fallback tìm sink theo id và gọi set_default_sink(sink).
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_output', id: 2});
    assert.deepEqual(control.setDefaultSinkCalls, [sink2]);

    // id không hợp lệ hoặc không tồn tại → bỏ qua an toàn.
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_output', id: -1});
    feat.onMessage({t: 'system.audio_cmd', cmd: 'set_output', id: 9999});
    assert.equal(control.changeOutputCalls.length, 1);
    assert.equal(control.setDefaultSinkCalls.length, 1);

    // Không rò tên thiết bị / origin ở log mức info trở lên.
    const nonDebugLogs = entries.filter(([lvl]) => lvl !== 'debug').map(([, m]) => m).join('\n');
    assert.equal(nonDebugLogs.includes('PrivateBuiltInSpeaker'), false);
    assert.equal(nonDebugLogs.includes('PrivateBtHeadphones'), false);
    assert.equal(nonDebugLogs.includes('SecretEarbuds'), false);
    assert.equal(nonDebugLogs.includes('SecretMonitorHdmi'), false);

    feat.destroy();
});
