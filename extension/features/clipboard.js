// Feature `clipboard` phía extension (Mốc 4):
// - Theo dõi `Meta.Selection` (`SELECTION_CLIPBOARD`), bỏ qua `PRIMARY`, `owner === null`,
//   MIME `x-kde-passwordManagerHint`, khi `isLocked` hoặc `clipboard-enabled === false`.
// - Cắt nội dung tối đa 32 KiB theo ranh giới code point UTF-8.
// - Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng với `node --test`.

export const PREFIX = 'clipboard';
export const MAX_CLIPBOARD_TEXT_BYTES = 32 * 1024;
export const MIN_MAX_ITEMS = 10;
export const MAX_MAX_ITEMS = 1000;
export const DEFAULT_MAX_ITEMS = 200;

const PASSWORD_HINT_MIME = 'x-kde-passwordManagerHint';
const utf8Encoder = new TextEncoder();

/**
 * Cắt chuỗi theo giới hạn byte UTF-8 tối đa mà không làm rách ký tự nhiều byte hay surrogate pair.
 * @param {*} text
 * @param {number} [maxBytes]
 * @returns {string}
 */
export function truncateUtf8(text, maxBytes = MAX_CLIPBOARD_TEXT_BYTES) {
    if (typeof text !== 'string' || text.length === 0)
        return '';
    if (typeof maxBytes !== 'number' || !Number.isFinite(maxBytes) || maxBytes <= 0)
        return '';
    const limit = Math.floor(maxBytes);
    if (utf8Encoder.encode(text).length <= limit)
        return text;

    let out = '';
    let used = 0;
    for (const ch of text) {
        const len = utf8Encoder.encode(ch).length;
        if (used + len > limit)
            break;
        out += ch;
        used += len;
    }
    return out;
}

/**
 * Chuẩn hoá `clipboard-max-items` về số nguyên trong `[MIN_MAX_ITEMS, MAX_MAX_ITEMS]`.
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
 * Quyết định thuần có ghi nhận sự kiện copy clipboard hay không.
 * @param {object} [ctx]
 * @returns {{capture: boolean, reason: string, clearSuppressed: boolean, truncated: string}}
 */
export function shouldCaptureClipboard({
    enabled = true,
    isLocked = false,
    hasOwner = true,
    isPasswordHint = false,
    text = '',
    suppressedText = null,
} = {}) {
    if (!enabled)
        return {capture: false, reason: 'disabled', clearSuppressed: false, truncated: ''};
    if (isLocked)
        return {capture: false, reason: 'locked', clearSuppressed: false, truncated: ''};
    if (!hasOwner)
        return {capture: false, reason: 'no-owner', clearSuppressed: false, truncated: ''};
    if (isPasswordHint)
        return {capture: false, reason: 'password-hint', clearSuppressed: false, truncated: ''};
    if (typeof text !== 'string' || text.trim().length === 0)
        return {capture: false, reason: 'empty', clearSuppressed: false, truncated: ''};

    const truncated = truncateUtf8(text, MAX_CLIPBOARD_TEXT_BYTES);
    if (truncated.trim().length === 0)
        return {capture: false, reason: 'empty', clearSuppressed: false, truncated: ''};

    if (suppressedText !== null && truncated === suppressedText)
        return {capture: false, reason: 'suppressed', clearSuppressed: true, truncated};

    return {capture: true, reason: 'ok', clearSuppressed: false, truncated};
}

/**
 * Khởi tạo feature `clipboard` phía extension.
 * Khi `shell === null`, nạp động `gi://Meta`, `gi://St` và `resource:///org/gnome/shell/ui/main.js`.
 * @param {{send?: (msg: object) => void, log?: object|null, settings?: object|null, shell?: object|null}} [ctx]
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let enabled = settings?.get_boolean?.('clipboard-enabled') ?? true;
    let maxItems = normalizeMaxItems(settings?.get_int?.('clipboard-max-items'));

    let captureSeq = 0;
    let suppressedWriteText = null;
    let lastWrittenText = null;
    let capturedCount = 0;
    let ignoredCount = 0;

    let mainRef = null;
    let selectionRef = null;
    let selectionSignalId = 0;
    let clipboardRef = null;
    let clipboardSelectionType = 1;
    let stClipboardType = 0;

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

    function clearPendingSuppression() {
        suppressedWriteText = null;
        captureSeq += 1;
    }

    function setup(env) {
        if (destroyed)
            return;

        const Main = env.Main ?? env;
        const Meta = env.Meta ?? null;
        const St = env.St ?? null;
        const display = env.globalDisplay ?? globalThis.global?.display ?? null;

        mainRef = Main;
        clipboardSelectionType = Meta?.SelectionType?.SELECTION_CLIPBOARD ?? 1;
        stClipboardType = St?.ClipboardType?.CLIPBOARD ?? 0;
        selectionRef = env.selection ?? display?.get_selection?.() ?? null;
        clipboardRef = env.clipboard ?? St?.Clipboard?.get_default?.() ?? null;

        enabled = settings?.get_boolean?.('clipboard-enabled') ?? true;
        maxItems = normalizeMaxItems(settings?.get_int?.('clipboard-max-items'));

        trackSignal(settings, 'changed::clipboard-enabled', () => {
            enabled = settings?.get_boolean?.('clipboard-enabled') ?? true;
            if (!enabled)
                clearPendingSuppression();
        });

        trackSignal(settings, 'changed::clipboard-max-items', () => {
            maxItems = normalizeMaxItems(settings?.get_int?.('clipboard-max-items'));
            if (!destroyed)
                send({t: 'clipboard.config', max_items: maxItems});
        });

        const onLockChange = () => {
            if (readIsLocked())
                clearPendingSuppression();
        };
        trackSignal(Main?.sessionMode, 'updated', onLockChange);
        trackSignal(Main?.screenShield, 'active-changed', onLockChange);

        if (selectionRef && typeof selectionRef.connect === 'function') {
            selectionSignalId = selectionRef.connect(
                'owner-changed',
                (_sel, selectionType, selectionSource) => {
                    if (destroyed || selectionType !== clipboardSelectionType)
                        return;

                    captureSeq += 1;
                    const seq = captureSeq;
                    const isLocked = readIsLocked();
                    if (!enabled || isLocked || selectionSource === null || selectionSource === undefined) {
                        suppressedWriteText = null;
                        ignoredCount += 1;
                        return;
                    }

                    const mimes =
                        selectionSource?.get_mimetypes?.() ??
                        selectionRef?.get_mimetypes?.(clipboardSelectionType) ??
                        [];
                    if (Array.isArray(mimes) && mimes.includes(PASSWORD_HINT_MIME)) {
                        suppressedWriteText = null;
                        ignoredCount += 1;
                        return;
                    }

                    if (!clipboardRef || typeof clipboardRef.get_text !== 'function') {
                        suppressedWriteText = null;
                        ignoredCount += 1;
                        return;
                    }

                    clipboardRef.get_text(stClipboardType, (_cb, text) => {
                        if (destroyed || seq !== captureSeq)
                            return;

                        const liveLocked = readIsLocked();
                        const decision = shouldCaptureClipboard({
                            enabled,
                            isLocked: liveLocked,
                            hasOwner: true,
                            isPasswordHint: false,
                            text,
                            suppressedText: suppressedWriteText,
                        });
                        // Luôn xoá trạng thái chặn vòng lặp sau một lần đánh giá.
                        suppressedWriteText = null;

                        if (decision.capture) {
                            capturedCount += 1;
                            log?.debug?.(`captured text (bytes=${utf8Encoder.encode(decision.truncated).length})`);
                            send({t: 'clipboard.copied', text: decision.truncated});
                        } else {
                            ignoredCount += 1;
                        }
                    });
                },
            );
        }
    }

    async function initAsync() {
        const [metaMod, stMod, Main] = await Promise.all([
            import('gi://Meta'),
            import('gi://St'),
            import('resource:///org/gnome/shell/ui/main.js'),
        ]);
        if (destroyed)
            return;
        setup({
            Meta: metaMod.default ?? metaMod,
            St: stMod.default ?? stMod,
            Main,
            globalDisplay: globalThis.global?.display ?? null,
        });
    }

    if (shell !== null) {
        setup(shell);
    } else {
        initAsync().catch(e => {
            log?.debug?.(`clipboard init skipped: ${e?.message ?? e}`);
        });
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || msg.t !== 'clipboard.write')
                return;
            if (readIsLocked())
                return;
            const truncated = truncateUtf8(msg.text, MAX_CLIPBOARD_TEXT_BYTES);
            if (!truncated)
                return;
            captureSeq += 1;
            suppressedWriteText = truncated;
            lastWrittenText = truncated;
            clipboardRef?.set_text?.(stClipboardType, truncated);
        },

        onClientReady() {
            if (destroyed)
                return;
            send({t: 'clipboard.config', max_items: maxItems});
        },

        stats() {
            return {
                enabled,
                maxItems,
                isLocked: readIsLocked(),
                capturedCount,
                ignoredCount,
                lastWrittenText,
                hasSelectionSignal: Boolean(selectionSignalId && selectionRef),
            };
        },

        destroy() {
            destroyed = true;
            clearPendingSuppression();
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
            clipboardRef = null;
            mainRef = null;
        },
    };
}
