// Backend giả lập cho kịch bản headless Mốc 3 (`systemFakeBackend.js`):
// Giả lập Gvc.MixerControl / sink / sink-inputs và theo dõi lệnh gọi OSD gốc trên GNOME Shell.

import Gio from 'gi://Gio';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import * as P from './probes.js';

function makeSignalMixin(target) {
    let nextId = 1;
    const listeners = new Map();
    target.connect = (signal, fn) => {
        const id = nextId++;
        listeners.set(id, {signal, fn});
        return id;
    };
    target.disconnect = id => {
        listeners.delete(id);
    };
    target.emit = (signal, ...args) => {
        for (const entry of [...listeners.values()]) {
            if (entry.signal === signal)
                entry.fn(target, ...args);
        }
    };
    return target;
}

function makeFakeStream({id, name, description = '', volume = 32768, muted = false, icon = 'audio-card-symbolic', onCommand}) {
    const stream = makeSignalMixin({
        _volume: volume,
        _muted: muted,
        get volume() {
            return this._volume;
        },
        set volume(v) {
            this._volume = v;
        },
        get_id: () => id,
        get_name: () => name,
        get_description: () => description,
        get_volume: () => stream._volume,
        get_is_muted: () => stream._muted,
        get_icon_name: () => icon,
        is_event_stream: () => false,
        is_virtual: () => false,
        push_volume() {
            onCommand?.({type: 'volume', id, volume: stream._volume});
            stream.emit('notify::volume');
        },
        change_is_muted(next) {
            stream._muted = Boolean(next);
            onCommand?.({type: 'mute', id, muted: stream._muted});
            stream.emit('notify::is-muted');
        },
    });
    return stream;
}

export class SystemFakeBackend {
    constructor() {
        this.commands = [];
        this.nativeShowCalls = [];
        this.nativeCancelCalls = [];
        this._restored = false;

        this._osdManager = Main.osdWindowManager;
        this._origShowOsdWindow = this._osdManager._showOsdWindow;
        const primaryIdx = Main.layoutManager.primaryIndex ?? 0;
        this._primaryOsdWin = this._osdManager._osdWindows?.[primaryIdx] ?? null;
        this._origPrimaryCancel = this._primaryOsdWin?.cancel ?? null;

        const self = this;
        this._osdManager._showOsdWindow = function (monitorIndex, icon, label, level, maxLevel) {
            self.nativeShowCalls.push({
                monitorIndex,
                icon: icon?.to_string?.() ?? String(icon ?? ''),
                label: label ?? null,
                level,
                maxLevel,
            });
            return self._origShowOsdWindow.call(this, monitorIndex, icon, label, level, maxLevel);
        };

        if (this._primaryOsdWin && this._origPrimaryCancel) {
            this._primaryOsdWin.cancel = function () {
                self.nativeCancelCalls.push(primaryIdx);
                return self._origPrimaryCancel.call(this);
            };
        }

        const recordCmd = cmd => this.commands.push(cmd);
        this.masterSink = makeFakeStream({
            id: 1,
            name: 'nusa-fake-sink',
            description: 'Nusa Speakers',
            volume: 39321, // ~60%
            muted: false,
            icon: 'audio-speakers-symbolic',
            onCommand: recordCmd,
        });
        this.headphonesSink = makeFakeStream({
            id: 2,
            name: 'nusa-fake-headphones',
            description: 'Nusa Headphones',
            volume: 45875, // ~70%
            muted: false,
            icon: 'audio-headphones-symbolic',
            onCommand: recordCmd,
        });
        this.sinks = [this.masterSink, this.headphonesSink];

        const makeFakeUiDevice = ({id, description, origin, icon, sink}) => ({
            get_id: () => id,
            get_description: () => description,
            get_origin: () => origin,
            get_icon_name: () => icon,
            _sink: sink,
        });
        const uiSpeakers = makeFakeUiDevice({
            id: 1,
            description: 'Nusa Speakers',
            origin: 'Built-in Audio',
            icon: 'audio-speakers-symbolic',
            sink: this.masterSink,
        });
        const uiHeadphones = makeFakeUiDevice({
            id: 2,
            description: 'Nusa Headphones',
            origin: 'Nusa BT Audio',
            icon: 'audio-headphones-symbolic',
            sink: this.headphonesSink,
        });
        const uiByStream = new Map([
            [this.masterSink, uiSpeakers],
            [this.headphonesSink, uiHeadphones],
        ]);
        const uiById = new Map([
            [1, uiSpeakers],
            [2, uiHeadphones],
        ]);

        this._presets = {
            'two-apps': () => [
                makeFakeStream({id: 101, name: 'Firefox', volume: 52428, icon: 'firefox', onCommand: recordCmd}),
                makeFakeStream({id: 102, name: 'Spotify', volume: 32768, icon: 'spotify', onCommand: recordCmd}),
            ],
            'four-apps': () => [
                makeFakeStream({id: 101, name: 'Firefox', volume: 52428, icon: 'firefox', onCommand: recordCmd}),
                makeFakeStream({id: 102, name: 'Spotify', volume: 32768, icon: 'spotify', onCommand: recordCmd}),
                makeFakeStream({id: 103, name: 'VLC', volume: 45875, icon: 'vlc', onCommand: recordCmd}),
                makeFakeStream({id: 104, name: 'Discord', volume: 26214, icon: 'discord', onCommand: recordCmd}),
            ],
            'empty': () => [],
        };

        this.control = makeSignalMixin({
            state: 1,
            volMaxNorm: 65536,
            defaultSink: this.masterSink,
            sinks: this.sinks,
            sinkInputs: this._presets['two-apps'](),
            get_state: () => this.control.state,
            get_vol_max_norm: () => this.control.volMaxNorm,
            get_default_sink: () => this.control.defaultSink,
            get_sinks: () => this.control.sinks,
            get_sink_inputs: () => this.control.sinkInputs,
            lookup_device_from_stream: stream => uiByStream.get(stream) ?? null,
            lookup_output_id: id => uiById.get(id) ?? null,
            change_output: uiDev => {
                if (!uiDev?._sink)
                    return false;
                this.control.defaultSink = uiDev._sink;
                recordCmd({type: 'output', id: uiDev.get_id()});
                this.control.emit('default-sink-changed');
                this.control.emit('active-output-update', uiDev.get_id());
                return true;
            },
            set_default_sink: sink => {
                if (!sink)
                    return false;
                this.control.defaultSink = sink;
                recordCmd({type: 'output', id: sink.get_id()});
                this.control.emit('default-sink-changed');
                this.control.emit('active-output-update', sink.get_id());
                return true;
            },
            lookup_stream_id: id => {
                const sink = this.control.sinks.find(s => s.get_id() === id);
                if (sink)
                    return sink;
                return this.control.sinkInputs.find(s => s.get_id() === id) ?? null;
            },
        });

        this._systemFeature = P.session()?.feature?.('system') ?? null;
        this._systemFeature?._setControlForTest?.(this.control);
    }

    resetCounters() {
        this.commands.length = 0;
        this.nativeShowCalls.length = 0;
        this.nativeCancelCalls.length = 0;
    }

    setAudioPreset(presetName) {
        const factory = this._presets[presetName];
        if (!factory)
            throw new Error(`unknown audio preset '${presetName}'`);
        const prev = this.control.sinkInputs;
        this.control.sinkInputs = factory();
        for (const s of prev)
            this.control.emit('stream-removed', s.get_id());
        for (const s of this.control.sinkInputs)
            this.control.emit('stream-added', s.get_id());
    }

    triggerOsd({iconName, label = null, level = 0.65, maxLevel = 1, useShowAll = false}) {
        const icon = Gio.Icon.new_for_string(iconName);
        if (useShowAll) {
            this._osdManager.showAll(icon, label, level, maxLevel);
            return;
        }
        const primaryIdx = Main.layoutManager.primaryIndex ?? 0;
        this._osdManager.show(icon, label, {[primaryIdx]: {level, maxLevel}});
    }

    restore() {
        if (this._restored)
            return;
        this._restored = true;
        this._osdManager._showOsdWindow = this._origShowOsdWindow;
        if (this._primaryOsdWin && this._origPrimaryCancel)
            this._primaryOsdWin.cancel = this._origPrimaryCancel;
        this._osdManager.hideAll?.();
        this._systemFeature?._setControlForTest?.(null);
    }
}
