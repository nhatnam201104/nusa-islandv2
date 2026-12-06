// Feature Hệ thống / OSD phía extension (Mốc 3, T8–T9):
// - Chặn OSD gốc của GNOME Shell (volume, mic, brightness) trên màn hình chính và chuyển sang notch.
// - Đồng bộ trạng thái Gvc.MixerControl (`system.audio_state`) và thực thi lệnh `system.audio_cmd`.
// Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng với `node --test`.

export const PREFIX = 'system';

const GVC_STATE_READY = 1;
const AUDIO_COALESCE_MS = 20;

/**
 * Trích danh sách tên icon từ `Gio.Icon` hoặc chuỗi biểu diễn.
 * @param {object|string|null|undefined} icon
 * @returns {string[]}
 */
function extractIconNames(icon) {
    if (!icon)
        return [];
    if (typeof icon.get_names === 'function') {
        const names = icon.get_names();
        if (Array.isArray(names))
            return names.filter(n => typeof n === 'string' && n.length > 0);
    }
    if (typeof icon.to_string === 'function') {
        const s = icon.to_string();
        return typeof s === 'string' && s.length > 0 ? [s] : [];
    }
    if (typeof icon === 'string' && icon.length > 0)
        return [icon];
    const s = String(icon);
    return s && s !== '[object Object]' ? [s] : [];
}

/**
 * Phân loại icon OSD của GNOME Shell thành `'volume' | 'mic' | 'brightness' | null`.
 * @param {object|string|null|undefined} icon
 * @returns {'volume'|'mic'|'brightness'|null}
 */
export function classifyOsdIcon(icon) {
    const names = extractIconNames(icon);
    for (const name of names) {
        if (name.startsWith('audio-volume-'))
            return 'volume';
        if (name.startsWith('microphone-sensitivity-') || name.startsWith('audio-input-microphone'))
            return 'mic';
        if (name.startsWith('display-brightness'))
            return 'brightness';
    }
    return null;
}

/**
 * Phân tích icon OSD: loại, trạng thái tắt tiếng (`-muted`), và tên icon chính.
 * @param {object|string|null|undefined} icon
 * @returns {{kind: 'volume'|'mic'|'brightness', muted: boolean, icon: string|null}|null}
 */
export function parseOsdIcon(icon) {
    const kind = classifyOsdIcon(icon);
    if (!kind)
        return null;
    const names = extractIconNames(icon);
    return {
        kind,
        muted: names.some(n => n.includes('-muted')),
        icon: names[0] ?? null,
    };
}

/**
 * Chuẩn hoá mức OSD về khoảng `[0.0, 1.5]` (an toàn khi `level` là `undefined`/`null` hoặc vượt ngưỡng).
 * @param {number|null|undefined} level
 * @param {number|null|undefined} [maxLevel]
 * @returns {number}
 */
export function normalizeOsdLevel(level, maxLevel = undefined) {
    if (typeof level !== 'number' || !Number.isFinite(level))
        return 0.0;
    const scaled = typeof maxLevel === 'number' && Number.isFinite(maxLevel) && maxLevel > 1.5
        ? level / maxLevel
        : level;
    return Math.min(1.5, Math.max(0.0, scaled));
}

/**
 * Điều kiện chặn OSD gốc trên màn hình chính: bật tuỳ chọn, không khoá máy, và notch không bị che.
 * @param {{takeoverEnabled?: boolean, overviewVisible?: boolean, primaryInFullscreen?: boolean, isLocked?: boolean}} [ctx]
 * @returns {boolean}
 */
export function shouldTakeoverOsd({
    takeoverEnabled = true,
    overviewVisible = false,
    primaryInFullscreen = false,
    isLocked = false,
} = {}) {
    return Boolean(takeoverEnabled) && !overviewVisible && !primaryInFullscreen && !isLocked;
}

/**
 * Lọc bỏ stream sự kiện ngắn và stream ảo khỏi danh sách app của mixer.
 * @param {object|null|undefined} stream
 * @returns {boolean}
 */
export function shouldIncludeStream(stream) {
    if (!stream)
        return false;
    const isEvent = typeof stream.is_event_stream === 'function'
        ? stream.is_event_stream()
        : Boolean(stream.is_event_stream);
    const isVirtual = typeof stream.is_virtual === 'function'
        ? stream.is_virtual()
        : Boolean(stream.is_virtual);
    return !isEvent && !isVirtual;
}

/**
 * Đọc tên icon từ một `Gvc.MixerStream`.
 * @param {object|null|undefined} stream
 * @returns {string|null}
 */
function readStreamIcon(stream) {
    const iconName = stream?.get_icon_name?.();
    if (typeof iconName === 'string' && iconName.length > 0)
        return iconName;
    const gicon = stream?.get_gicon?.();
    const str = gicon?.to_string?.();
    return typeof str === 'string' && str.length > 0 ? str : null;
}

/**
 * Quy đổi volume thô của `Gvc.MixerStream` về `[0.0, 1.5]`, bảo vệ trường hợp `volMaxNorm <= 0`.
 * @param {object|null|undefined} stream
 * @param {number} volMaxNorm
 * @returns {number}
 */
function normalizeStreamVolume(stream, volMaxNorm) {
    if (!stream || !(volMaxNorm > 0))
        return 0.0;
    const raw = typeof stream.get_volume === 'function' ? stream.get_volume() : stream.volume;
    if (typeof raw !== 'number' || !Number.isFinite(raw))
        return 0.0;
    return Math.min(1.5, Math.max(0.0, raw / volMaxNorm));
}

/**
 * Ánh xạ `Gvc.MixerControl` sang payload `system.audio_state` (`{master, apps, outputs}`), hoặc `null` nếu chưa READY.
 * @param {object|null|undefined} control
 * @returns {{master: object|null, apps: object[], outputs: object[]}|null}
 */
export function mapMixerControlToAudioState(control) {
    if (!control || control.get_state?.() !== GVC_STATE_READY)
        return null;

    const rawMax = control.get_vol_max_norm?.();
    const volMaxNorm = typeof rawMax === 'number' && Number.isFinite(rawMax) && rawMax > 0 ? rawMax : 0;

    const sink = control.get_default_sink?.() ?? null;
    const master = sink
        ? {
            id: sink.get_id?.() ?? 0,
            name: sink.get_description?.() || sink.get_name?.() || '',
            volume: normalizeStreamVolume(sink, volMaxNorm),
            muted: Boolean(sink.get_is_muted?.()),
            icon: readStreamIcon(sink),
        }
        : null;

    const sinkInputs = control.get_sink_inputs?.() ?? [];
    const apps = [];
    for (const stream of sinkInputs) {
        if (!shouldIncludeStream(stream))
            continue;
        apps.push({
            id: stream.get_id?.() ?? 0,
            name: stream.get_name?.() || stream.get_description?.() || '',
            volume: normalizeStreamVolume(stream, volMaxNorm),
            muted: Boolean(stream.get_is_muted?.()),
            icon: readStreamIcon(stream),
        });
    }

    const sinks = control.get_sinks?.() ?? [];
    const outputs = [];
    const seenOutputIds = new Set();
    const defaultSinkId = sink?.get_id?.();
    for (const s of sinks) {
        if (!s)
            continue;
        const uiDev = control.lookup_device_from_stream?.(s) ?? null;
        const id = uiDev?.get_id?.() ?? s.get_id?.() ?? 0;
        if (seenOutputIds.has(id))
            continue;
        seenOutputIds.add(id);

        const rawOrigin = uiDev?.get_origin?.();
        const origin = typeof rawOrigin === 'string' && rawOrigin.length > 0 ? rawOrigin : null;
        const uiIcon = uiDev?.get_icon_name?.();
        const icon = typeof uiIcon === 'string' && uiIcon.length > 0 ? uiIcon : readStreamIcon(s);
        const sId = s.get_id?.();
        const active = sink !== null && (
            s === sink || (sId !== undefined && defaultSinkId !== undefined && sId === defaultSinkId)
        );
        outputs.push({
            id,
            name: uiDev?.get_description?.() || s.get_description?.() || s.get_name?.() || '',
            origin,
            icon,
            active,
        });
    }

    return {master, apps, outputs};
}

/**
 * Gom nhiều sự kiện audio dồn dập trong cùng chu kỳ thành một lần phát duy nhất.
 * @param {() => void} fn
 * @param {number} [delayMs]
 * @param {{schedule: (cb: () => void, ms: number) => *, cancel: (id: *) => void}|null} [scheduler]
 * @returns {{trigger(): void, flush(): void, cancel(): void}}
 */
export function createAudioThrottle(fn, delayMs = AUDIO_COALESCE_MS, scheduler = null) {
    const sched = scheduler ?? {
        schedule: (cb, ms) => setTimeout(cb, ms),
        cancel: id => clearTimeout(id),
    };
    let pendingId = 0;

    function cancel() {
        if (pendingId) {
            sched.cancel(pendingId);
            pendingId = 0;
        }
    }

    function trigger() {
        if (pendingId)
            return;
        pendingId = sched.schedule(() => {
            pendingId = 0;
            fn();
        }, delayMs);
    }

    function flush() {
        cancel();
        fn();
    }

    return {trigger, flush, cancel};
}

/**
 * Khởi tạo feature `system` phía extension.
 * Khi `shell === null`, nạp động module GNOME Shell và `gi://GLib`; khi truyền `shell` (test), chạy đồng bộ.
 * @param {{send?: (msg: object) => void, log?: object, settings?: object|null, shell?: object|null}} [ctx]
 * @returns {{onMessage(msg: object): void, onClientReady(): void, destroy(): void, _setControlForTest(ctrl: object|null): void}}
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let takeoverEnabled = settings?.get_boolean?.('system-takeover-osd') ?? true;
    let overviewOpen = false;

    let osdManager = null;
    let origShow = null;
    let origShowAll = null;

    let defaultControl = null;
    let control = null;
    let throttle = null;
    let lastSentAudioJson = null;

    const rootSignals = [];
    const controlSignals = [];
    const streamSignals = new Map();

    function trackSignal(bucket, obj, signal, handler) {
        if (!obj || typeof obj.connect !== 'function')
            return;
        const id = obj.connect(signal, handler);
        if (id !== undefined && id !== null)
            bucket.push([obj, id]);
    }

    function disconnectBucket(bucket) {
        while (bucket.length > 0) {
            const [obj, id] = bucket.pop();
            try {
                obj?.disconnect?.(id);
            } catch {
                // Đối tượng có thể đã bị shell huỷ trước.
            }
        }
    }

    function disconnectStreams() {
        for (const [stream, ids] of streamSignals.entries()) {
            for (const id of ids) {
                try {
                    stream?.disconnect?.(id);
                } catch {
                    // Stream đã thoát trước khi ngắt kết nối.
                }
            }
        }
        streamSignals.clear();
    }

    function syncTrackedStreams() {
        if (destroyed || !control) {
            disconnectStreams();
            return;
        }
        const active = new Set();
        const defaultSink = control.get_default_sink?.() ?? null;
        if (defaultSink)
            active.add(defaultSink);
        for (const stream of control.get_sink_inputs?.() ?? []) {
            if (shouldIncludeStream(stream))
                active.add(stream);
        }

        for (const [stream, ids] of streamSignals.entries()) {
            if (!active.has(stream)) {
                for (const id of ids) {
                    try {
                        stream?.disconnect?.(id);
                    } catch {
                        // Stream đã thoát.
                    }
                }
                streamSignals.delete(stream);
            }
        }

        for (const stream of active) {
            if (streamSignals.has(stream) || typeof stream.connect !== 'function')
                continue;
            const volId = stream.connect('notify::volume', () => throttle?.trigger());
            const muteId = stream.connect('notify::is-muted', () => throttle?.trigger());
            const ids = [volId, muteId].filter(id => id !== undefined && id !== null);
            streamSignals.set(stream, ids);
        }
    }

    function emitAudioState({force = false} = {}) {
        if (destroyed || !control)
            return;
        const state = mapMixerControlToAudioState(control);
        if (!state)
            return;
        const json = JSON.stringify(state);
        if (!force && json === lastSentAudioJson)
            return;
        lastSentAudioJson = json;
        log?.debug?.(
            `audio_state master=${state.master !== null} apps=${state.apps.length} outputs=${state.outputs.length}`,
        );
        send({t: 'system.audio_state', ...state});
    }

    function attachControl(nextControl) {
        disconnectStreams();
        disconnectBucket(controlSignals);
        throttle?.cancel();
        lastSentAudioJson = null;
        control = nextControl ?? null;

        if (destroyed || !control)
            return;

        trackSignal(controlSignals, control, 'state-changed', () => {
            syncTrackedStreams();
            if (control.get_state?.() === GVC_STATE_READY)
                throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'default-sink-changed', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'stream-added', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'stream-changed', () => {
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'stream-removed', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'output-added', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'output-removed', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });
        trackSignal(controlSignals, control, 'active-output-update', () => {
            syncTrackedStreams();
            throttle?.trigger();
        });

        syncTrackedStreams();
        if (control.get_state?.() === GVC_STATE_READY)
            emitAudioState({force: true});
    }

    function setup(env) {
        if (destroyed)
            return;

        const Main = env.Main ?? env;
        const Volume = env.Volume ?? null;
        const GLib = env.GLib ?? null;
        const globalDisplay = env.globalDisplay ?? globalThis.global?.display ?? null;

        const scheduler = env.scheduler ?? (
            GLib?.timeout_add && GLib?.source_remove
                ? {
                    schedule: (cb, ms) => {
                        if (ms <= 0 && GLib.idle_add) {
                            return GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                                cb();
                                return GLib.SOURCE_REMOVE;
                            });
                        }
                        return GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
                            cb();
                            return GLib.SOURCE_REMOVE;
                        });
                    },
                    cancel: id => GLib.source_remove(id),
                }
                : null
        );
        throttle = createAudioThrottle(() => emitAudioState({force: false}), AUDIO_COALESCE_MS, scheduler);

        takeoverEnabled = settings?.get_boolean?.('system-takeover-osd') ?? true;
        trackSignal(rootSignals, settings, 'changed::system-takeover-osd', () => {
            takeoverEnabled = settings?.get_boolean?.('system-takeover-osd') ?? true;
        });

        overviewOpen = Boolean(Main?.overview?.visible);
        const syncVisibility = () => {
            if (!Main?.overview?.visible && overviewOpen)
                return;
            overviewOpen = Boolean(Main?.overview?.visible);
        };

        trackSignal(rootSignals, Main?.overview, 'showing', () => {
            overviewOpen = true;
        });
        trackSignal(rootSignals, Main?.overview, 'hidden', () => {
            overviewOpen = false;
        });
        trackSignal(rootSignals, globalDisplay, 'in-fullscreen-changed', syncVisibility);
        trackSignal(rootSignals, Main?.layoutManager, 'monitors-changed', syncVisibility);

        osdManager = Main?.osdWindowManager ?? null;
        if (osdManager && typeof osdManager.show === 'function' && typeof osdManager.showAll === 'function') {
            origShow = osdManager.show;
            origShowAll = osdManager.showAll;

            osdManager.show = function (icon, label, levels) {
                const primaryIndex = Main?.layoutManager?.primaryIndex ?? 0;
                const primaryInFullscreen = Boolean(Main?.layoutManager?.primaryMonitor?.inFullscreen);
                const parsed = parseOsdIcon(icon);
                const canTakeover = !destroyed && shouldTakeoverOsd({
                    takeoverEnabled,
                    overviewVisible: overviewOpen || Boolean(Main?.overview?.visible),
                    primaryInFullscreen,
                    isLocked: Boolean(Main?.sessionMode?.isLocked || Main?.screenShield?.locked),
                });

                if (canTakeover && parsed && levels?.[primaryIndex]) {
                    const entry = levels[primaryIndex];
                    const rawLevel = typeof entry === 'number' ? entry : entry?.level;
                    const maxLevel = typeof entry === 'object' && entry !== null ? entry.maxLevel : undefined;
                    const level = normalizeOsdLevel(rawLevel, maxLevel);

                    osdManager._osdWindows?.[primaryIndex]?.cancel?.();
                    send({
                        t: 'system.osd',
                        kind: parsed.kind,
                        level,
                        muted: parsed.muted,
                        icon: parsed.icon,
                        label: label ?? null,
                    });

                    // Chuyển tiếp các màn hình phụ nếu có để không mất OSD ở màn khác.
                    const remaining = Array.isArray(levels) ? [...levels] : {...levels};
                    if (Array.isArray(remaining))
                        remaining[primaryIndex] = undefined;
                    else
                        delete remaining[primaryIndex];

                    const hasOtherMonitors = Object.keys(remaining).some(
                        k => k !== String(primaryIndex) && Boolean(remaining[k]),
                    );
                    if (hasOtherMonitors)
                        return origShow.call(this, icon, label, remaining);
                    return undefined;
                }

                return origShow.call(this, icon, label, levels);
            };

            osdManager.showAll = function (icon, label, level, maxLevel) {
                const primaryIndex = Main?.layoutManager?.primaryIndex ?? 0;
                const primaryInFullscreen = Boolean(Main?.layoutManager?.primaryMonitor?.inFullscreen);
                const parsed = parseOsdIcon(icon);
                const canTakeover = !destroyed && shouldTakeoverOsd({
                    takeoverEnabled,
                    overviewVisible: overviewOpen || Boolean(Main?.overview?.visible),
                    primaryInFullscreen,
                    isLocked: Boolean(Main?.sessionMode?.isLocked || Main?.screenShield?.locked),
                });

                if (canTakeover && parsed) {
                    const normLevel = normalizeOsdLevel(level, maxLevel);
                    osdManager._osdWindows?.[primaryIndex]?.cancel?.();
                    send({
                        t: 'system.osd',
                        kind: parsed.kind,
                        level: normLevel,
                        muted: parsed.muted,
                        icon: parsed.icon,
                        label: label ?? null,
                    });

                    const windows = osdManager._osdWindows ?? [];
                    for (let i = 0; i < windows.length; i++) {
                        if (i !== primaryIndex)
                            osdManager._showOsdWindow?.(i, icon, label, level, maxLevel);
                    }
                    return undefined;
                }

                return origShowAll.call(this, icon, label, level, maxLevel);
            };
        }

        defaultControl = env.mixerControl ?? Volume?.getMixerControl?.() ?? null;
        attachControl(defaultControl);
    }

    async function initAsync() {
        const [Main, Volume, glibMod] = await Promise.all([
            import('resource:///org/gnome/shell/ui/main.js'),
            import('resource:///org/gnome/shell/ui/status/volume.js'),
            import('gi://GLib'),
        ]);
        if (destroyed)
            return;
        setup({
            Main,
            Volume,
            GLib: glibMod.default ?? glibMod,
            globalDisplay: globalThis.global?.display ?? null,
        });
    }

    if (shell !== null) {
        setup(shell);
    } else {
        initAsync().catch(e => {
            log?.debug?.(`system init skipped: ${e?.message ?? e}`);
        });
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || msg.t !== 'system.audio_cmd')
                return;
            if (!control || control.get_state?.() !== GVC_STATE_READY)
                return;

            const rawMax = control.get_vol_max_norm?.();
            const volMaxNorm = typeof rawMax === 'number' && Number.isFinite(rawMax) && rawMax > 0 ? rawMax : 0;

            switch (msg.cmd) {
            case 'set_volume': {
                const sink = control.get_default_sink?.() ?? null;
                if (sink && volMaxNorm > 0 && typeof msg.volume === 'number' && Number.isFinite(msg.volume)) {
                    sink.volume = Math.min(1.5, Math.max(0.0, msg.volume)) * volMaxNorm;
                    sink.push_volume?.();
                }
                break;
            }
            case 'set_mute': {
                const sink = control.get_default_sink?.() ?? null;
                if (sink && typeof msg.muted === 'boolean')
                    sink.change_is_muted?.(msg.muted);
                break;
            }
            case 'set_stream_volume': {
                const stream = control.lookup_stream_id?.(msg.id) ?? null;
                if (stream && volMaxNorm > 0 && typeof msg.volume === 'number' && Number.isFinite(msg.volume)) {
                    stream.volume = Math.min(1.5, Math.max(0.0, msg.volume)) * volMaxNorm;
                    stream.push_volume?.();
                }
                break;
            }
            case 'set_stream_mute': {
                const stream = control.lookup_stream_id?.(msg.id) ?? null;
                if (stream && typeof msg.muted === 'boolean')
                    stream.change_is_muted?.(msg.muted);
                break;
            }
            case 'set_output': {
                if (typeof msg.id !== 'number' || !Number.isInteger(msg.id) || msg.id < 0)
                    break;
                const uiDev = control.lookup_output_id?.(msg.id) ?? null;
                if (uiDev && typeof control.change_output === 'function') {
                    control.change_output(uiDev);
                    break;
                }
                const targetSink = (control.get_sinks?.() ?? []).find(s => s?.get_id?.() === msg.id)
                    ?? control.lookup_stream_id?.(msg.id)
                    ?? null;
                if (targetSink)
                    control.set_default_sink?.(targetSink);
                break;
            }
            default:
                log?.warn?.(`unknown audio cmd '${msg.cmd}'`);
            }
        },

        onClientReady() {
            if (destroyed)
                return;
            emitAudioState({force: true});
        },

        destroy() {
            destroyed = true;
            throttle?.cancel();
            throttle = null;

            if (osdManager) {
                if (origShow)
                    osdManager.show = origShow;
                if (origShowAll)
                    osdManager.showAll = origShowAll;
            }
            origShow = null;
            origShowAll = null;
            osdManager = null;

            disconnectStreams();
            disconnectBucket(controlSignals);
            disconnectBucket(rootSignals);
            control = null;
            defaultControl = null;
            lastSentAudioJson = null;
        },

        /** Chỉ dùng cho kịch bản kiểm thử headless để gắn/gỡ `FakeMixerControl`. */
        _setControlForTest(nextControl) {
            if (destroyed)
                return;
            attachControl(nextControl ?? defaultControl);
        },
    };
}
