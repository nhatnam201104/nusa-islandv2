// Feature `calendar` phía extension (Mốc 6a):
// - Đồng bộ 4 khoá GSettings (`calendar-sync-eds`, `timer-focus-minutes`, `timer-break-minutes`,
//   `timer-sound`) sang tin `calendar.config`.
// - Phát âm nhẹ qua `global.display?.get_sound_player?.()?.play_from_theme?.('complete', 'Timer', null)`
//   khi nhận `calendar.timer_done` có `play_sound === true`.
// - Xuất `latestTimerState()` và `stats()` phục vụ kiểm thử đơn vị & headless.
// Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng với `node --test`.

export const PREFIX = 'calendar';

export const MIN_FOCUS_MIN = 5;
export const MAX_FOCUS_MIN = 60;
export const DEFAULT_FOCUS_MIN = 25;
export const MIN_BREAK_MIN = 1;
export const MAX_BREAK_MIN = 30;
export const DEFAULT_BREAK_MIN = 5;

function clampInt(value, min, max, fallback) {
    if (typeof value !== 'number' || !Number.isFinite(value))
        return fallback;
    const intVal = Math.trunc(value);
    return Math.min(max, Math.max(min, intVal));
}

/**
 * Chuẩn hoá cấu hình calendar/timer về đúng miền giá trị hợp lệ.
 *
 * @param {object|null|undefined} cfg
 * @returns {{syncEds: boolean, focusMin: number, breakMin: number, sound: boolean}}
 */
export function normalizeCalendarConfig(cfg) {
    return {
        syncEds: cfg?.syncEds !== undefined ? Boolean(cfg.syncEds) : true,
        focusMin: clampInt(cfg?.focusMin, MIN_FOCUS_MIN, MAX_FOCUS_MIN, DEFAULT_FOCUS_MIN),
        breakMin: clampInt(cfg?.breakMin, MIN_BREAK_MIN, MAX_BREAK_MIN, DEFAULT_BREAK_MIN),
        sound: cfg?.sound !== undefined ? Boolean(cfg.sound) : true,
    };
}

/**
 * Đọc 4 khoá GSettings của Mốc 6a với giá trị mặc định an toàn khi thiếu `settings`.
 *
 * @param {object|null|undefined} settings
 * @returns {{syncEds: boolean, focusMin: number, breakMin: number, sound: boolean}}
 */
export function readCalendarSettings(settings) {
    return normalizeCalendarConfig({
        syncEds: settings?.get_boolean?.('calendar-sync-eds'),
        focusMin: settings?.get_int?.('timer-focus-minutes'),
        breakMin: settings?.get_int?.('timer-break-minutes'),
        sound: settings?.get_boolean?.('timer-sound'),
    });
}

/**
 * Đóng gói cấu hình sang payload JSON `calendar.config`.
 *
 * @param {{syncEds: boolean, focusMin: number, breakMin: number, sound: boolean}} cfg
 * @returns {{t: 'calendar.config', sync_eds: boolean, focus_min: number, break_min: number, sound: boolean}}
 */
export function configToWire(cfg) {
    return {
        t: 'calendar.config',
        sync_eds: Boolean(cfg.syncEds),
        focus_min: cfg.focusMin,
        break_min: cfg.breakMin,
        sound: Boolean(cfg.sound),
    };
}

/**
 * Khởi tạo feature `calendar` phía extension.
 *
 * @param {{send?: (msg: object) => void, log?: object|null, settings?: object|null, shell?: object|null}} [ctx]
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let config = readCalendarSettings(settings);
    let lastTimerState = null;
    let lastTimerDone = null;
    let timerStateCount = 0;
    let timerDoneCount = 0;
    let soundsPlayedCount = 0;

    const trackedSignals = [];

    function trackSignal(obj, signal, handler) {
        if (!obj || typeof obj.connect !== 'function')
            return;
        const id = obj.connect(signal, handler);
        if (id !== undefined && id !== null && id !== 0)
            trackedSignals.push([obj, id]);
    }

    function sendConfig() {
        if (destroyed)
            return;
        config = readCalendarSettings(settings);
        send(configToWire(config));
    }

    for (const key of [
        'calendar-sync-eds',
        'timer-focus-minutes',
        'timer-break-minutes',
        'timer-sound',
    ]) {
        trackSignal(settings, `changed::${key}`, sendConfig);
    }

    function playCompletionSound() {
        const display = shell?.globalDisplay ?? globalThis.global?.display ?? null;
        const player = display?.get_sound_player?.() ?? null;
        if (typeof player?.play_from_theme === 'function') {
            try {
                player.play_from_theme('complete', 'Timer', null);
                soundsPlayedCount += 1;
            } catch (e) {
                log?.debug?.(`timer sound skipped: ${e?.message ?? e}`);
            }
        }
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || typeof msg !== 'object')
                return;
            if (msg.t === 'calendar.timer_state') {
                timerStateCount += 1;
                lastTimerState = {
                    t: 'calendar.timer_state',
                    phase: msg.phase === 'running' || msg.phase === 'paused' ? msg.phase : 'idle',
                    mode: msg.mode === 'break' ? 'break' : 'focus',
                    total_ms: Number.isFinite(msg.total_ms) ? Math.max(0, Math.round(msg.total_ms)) : 0,
                    remaining_ms: Number.isFinite(msg.remaining_ms) ? Math.max(0, Math.round(msg.remaining_ms)) : 0,
                    at_ms: Number.isFinite(msg.at_ms) ? msg.at_ms : 0,
                };
                log?.debug?.(`timer_state phase=${lastTimerState.phase} mode=${lastTimerState.mode}`);
            } else if (msg.t === 'calendar.timer_done') {
                timerDoneCount += 1;
                lastTimerDone = {
                    t: 'calendar.timer_done',
                    mode: msg.mode === 'break' ? 'break' : 'focus',
                    play_sound: Boolean(msg.play_sound),
                };
                if (msg.play_sound === true)
                    playCompletionSound();
            }
        },

        onClientReady() {
            if (destroyed)
                return;
            lastTimerState = null;
            sendConfig();
        },

        latestTimerState() {
            return lastTimerState ? {...lastTimerState} : null;
        },

        stats() {
            return {
                config: {...config},
                timerStateCount,
                timerDoneCount,
                soundsPlayedCount,
                lastTimerDone: lastTimerDone ? {...lastTimerDone} : null,
                signalCount: trackedSignals.length,
            };
        },

        destroy() {
            destroyed = true;
            while (trackedSignals.length > 0) {
                const [obj, id] = trackedSignals.pop();
                try {
                    obj?.disconnect?.(id);
                } catch {
                    // Settings có thể đã bị shell giải phóng trước.
                }
            }
            lastTimerState = null;
            lastTimerDone = null;
        },
    };
}
