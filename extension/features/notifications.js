// Feature `notifications` phía extension (tab Thông báo đồng bộ 2 chiều với Main.messageTray).
// Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng `node --test`.

export const PREFIX = 'notifications';
export const DEFAULT_ENABLED = true;
export const DEFAULT_BANNER_PREVIEW = true;
export const MIN_MAX_ITEMS = 10;
export const MAX_MAX_ITEMS = 200;
export const DEFAULT_MAX_ITEMS = 50;

export const MAX_APP_NAME_BYTES = 128;
export const MAX_ICON_BYTES = 256;
export const MAX_TITLE_BYTES = 256;
export const MAX_BODY_BYTES = 512;

const NOTIFICATION_DESTROYED_DISMISSED = 2;
const DESKTOP_NOTIFICATIONS_SCHEMA = 'org.gnome.desktop.notifications';
const utf8Encoder = new TextEncoder();

/**
 * Chuẩn hoá `notifications-max-items` về số nguyên trong `[MIN_MAX_ITEMS, MAX_MAX_ITEMS]`.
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
 * Cắt chuỗi an toàn theo ranh giới ký tự UTF-8 không vượt quá `maxBytes`.
 * @param {*} text
 * @param {number} maxBytes
 * @returns {string}
 */
export function truncateUtf8(text, maxBytes) {
    if (typeof text !== 'string' || text.length === 0 || maxBytes <= 0)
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
 * Gỡ thẻ Pango/HTML đơn giản (khi `useBodyMarkup === true`) và gom khoảng trắng về 1 dòng.
 * @param {*} text
 * @param {boolean} [useMarkup=false]
 * @returns {string}
 */
export function stripMarkup(text, useMarkup = false) {
    if (typeof text !== 'string')
        return '';
    let clean = text;
    if (useMarkup) {
        clean = clean
            .replace(/<[^>]+>/g, ' ')
            .replace(/&lt;/g, '<')
            .replace(/&gt;/g, '>')
            .replace(/&quot;/g, '"')
            .replace(/&#39;|&apos;/g, "'")
            .replace(/&amp;/g, '&');
    }
    return clean.replace(/\s+/g, ' ').trim();
}

function firstIconNameFromGIcon(gicon) {
    if (!gicon)
        return null;
    if (typeof gicon.get_names === 'function') {
        const names = gicon.get_names();
        if (Array.isArray(names)) {
            const first = names.find(n => typeof n === 'string' && n.trim().length > 0);
            if (first)
                return first.trim();
        }
    }
    if (typeof gicon.iconName === 'string' && gicon.iconName.trim().length > 0)
        return gicon.iconName.trim();
    if (typeof gicon === 'string' && gicon.trim().length > 0)
        return gicon.trim();
    return null;
}

/**
 * Trích tên icon từ Notification trước, fallback sang `source.icon` (GNOME Shell 50).
 * @param {object|null|undefined} notification
 * @param {object|null|undefined} source
 * @returns {string|null}
 */
export function extractNotificationIcon(notification, source) {
    const candidates = [
        typeof notification?.iconName === 'string' ? notification.iconName.trim() : null,
        firstIconNameFromGIcon(notification?.gicon),
        firstIconNameFromGIcon(source?.icon),
        firstIconNameFromGIcon(source?.gicon),
        typeof source?.iconName === 'string' ? source.iconName.trim() : null,
    ];
    for (const candidate of candidates) {
        if (typeof candidate === 'string' && candidate.length > 0)
            return truncateUtf8(candidate, MAX_ICON_BYTES);
    }
    return null;
}

/**
 * Quy đổi `MessageTray.Urgency` (0..3) hoặc chuỗi sang enum giao thức.
 * @param {*} urgency
 * @returns {'low'|'normal'|'high'|'critical'}
 */
export function mapUrgency(urgency) {
    if (urgency === 0 || urgency === 'low')
        return 'low';
    if (urgency === 2 || urgency === 'high')
        return 'high';
    if (urgency === 3 || urgency === 'critical')
        return 'critical';
    return 'normal';
}

function readTimestampMs(datetime) {
    if (typeof datetime === 'number' && Number.isFinite(datetime) && datetime >= 0)
        return Math.trunc(datetime);
    if (datetime && typeof datetime.to_unix === 'function') {
        const unixSec = datetime.to_unix();
        if (Number.isFinite(unixSec) && unixSec >= 0)
            return Math.trunc(unixSec * 1000);
    }
    return Date.now();
}

/**
 * Chuyển đổi một cặp `(notification, source)` của GNOME Shell sang object dây `NotificationItem`.
 * @param {number} id
 * @param {object} notification
 * @param {object|null|undefined} source
 * @returns {object}
 */
export function serializeNotification(id, notification, source) {
    const useMarkup = Boolean(notification?.useBodyMarkup ?? notification?.use_body_markup);
    const appName = truncateUtf8(stripMarkup(source?.title ?? '', false), MAX_APP_NAME_BYTES);
    const title = truncateUtf8(stripMarkup(notification?.title ?? '', false), MAX_TITLE_BYTES);
    const body = truncateUtf8(stripMarkup(notification?.body ?? '', useMarkup), MAX_BODY_BYTES);
    return {
        id,
        app_name: appName,
        icon: extractNotificationIcon(notification, source),
        title,
        body,
        timestamp_ms: readTimestampMs(notification?.datetime),
        urgency: mapUrgency(notification?.urgency),
        resident: Boolean(notification?.resident),
    };
}

/**
 * Khởi tạo feature `notifications` phía extension.
 * Khi `shell === null`, nạp động `gi://Gio` và `resource:///org/gnome/shell/ui/main.js`.
 * @param {{send?: (msg: object) => void, log?: object|null, settings?: object|null, shell?: object|null}} [ctx]
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let enabled = settings?.get_boolean?.('notifications-enabled') ?? DEFAULT_ENABLED;
    let bannerPreview = settings?.get_boolean?.('notifications-banner-preview') ?? DEFAULT_BANNER_PREVIEW;
    let maxItems = normalizeMaxItems(settings?.get_int?.('notifications-max-items'));
    let dnd = false;

    let nextId = 1;
    let incomingCount = 0;
    let activatedCount = 0;
    let dismissedCount = 0;

    let mainRef = null;
    let trayRef = null;
    let desktopSettings = null;

    const trackedSignals = [];
    const sourceSignals = new Map();
    const notifSignals = new Map();
    const notifToId = new WeakMap();
    const idToEntry = new Map();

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

    function sendConfig() {
        if (destroyed)
            return;
        send({
            t: 'notifications.config',
            enabled,
            banner_preview: bannerPreview,
            dnd,
            max_items: maxItems,
        });
    }

    function collectSerializedItems() {
        const items = [];
        for (const [id, entry] of idToEntry.entries()) {
            items.push(serializeNotification(id, entry.notification, entry.source));
        }
        items.sort((a, b) => b.timestamp_ms - a.timestamp_ms || b.id - a.id);
        return items.slice(0, maxItems);
    }

    function syncNativeBannerSuppression() {
        if (!trayRef || !('bannerBlocked' in trayRef))
            return;
        trayRef.bannerBlocked = Boolean(!destroyed && enabled && bannerPreview);
    }

    function acknowledgeIfPreviewing(notification) {
        if (!enabled || !bannerPreview || readIsLocked())
            return;
        try {
            notification.acknowledged = true;
            if (!dnd)
                notification.playSound?.();
        } catch (e) {
            log?.debug?.(`acknowledge notification failed: ${e?.message ?? e}`);
        }
    }

    function sendSync() {
        if (destroyed)
            return;
        const items = !enabled || readIsLocked() ? [] : collectSerializedItems();
        send({t: 'notifications.sync', items});
    }

    function untrackNotification(notification) {
        const sigs = notifSignals.get(notification);
        if (sigs) {
            for (const sigId of sigs) {
                try {
                    notification.disconnect?.(sigId);
                } catch {
                    // Bỏ qua nếu notification đã dispose.
                }
            }
            notifSignals.delete(notification);
        }
        const id = notifToId.get(notification);
        if (id !== undefined) {
            notifToId.delete(notification);
            idToEntry.delete(id);
        }
    }

    function trackNotification(source, notification, emitIncoming) {
        if (!notification || destroyed)
            return;
        let id = notifToId.get(notification);
        const alreadyTracked = id !== undefined;
        if (!alreadyTracked) {
            id = nextId++;
            notifToId.set(notification, id);
        }
        idToEntry.set(id, {notification, source});

        if (!alreadyTracked && typeof notification.connect === 'function') {
            const onUpdate = () => sendSync();
            const onDestroy = () => {
                untrackNotification(notification);
                sendSync();
            };
            const ids = [
                notification.connect('notify::title', onUpdate),
                notification.connect('notify::body', onUpdate),
                notification.connect('notify::urgency', onUpdate),
                notification.connect('notify::acknowledged', () => {
                    if (destroyed || notification.acknowledged)
                        return;
                    if (enabled && !readIsLocked()) {
                        acknowledgeIfPreviewing(notification);
                        incomingCount += 1;
                        send({
                            t: 'notifications.incoming',
                            ...serializeNotification(id, notification, source),
                        });
                    }
                }),
                notification.connect('destroy', onDestroy),
            ].filter(Boolean);
            notifSignals.set(notification, ids);
        }

        if (emitIncoming && enabled && !readIsLocked()) {
            acknowledgeIfPreviewing(notification);
            incomingCount += 1;
            send({
                t: 'notifications.incoming',
                ...serializeNotification(id, notification, source),
            });
        }
    }

    function untrackSource(source) {
        const sigs = sourceSignals.get(source);
        if (sigs) {
            for (const sigId of sigs) {
                try {
                    source.disconnect?.(sigId);
                } catch {
                    // Bỏ qua nếu source đã dispose.
                }
            }
            sourceSignals.delete(source);
        }
        for (const [, entry] of [...idToEntry.entries()]) {
            if (entry.source === source)
                untrackNotification(entry.notification);
        }
    }

    function watchSource(source, emitIncoming) {
        if (!source || destroyed || sourceSignals.has(source))
            return;
        if (typeof source.connect === 'function') {
            const ids = [
                source.connect('notification-added', (_src, notification) => {
                    trackNotification(source, notification, true);
                }),
                source.connect('notification-removed', (_src, notification) => {
                    untrackNotification(notification);
                    sendSync();
                }),
                source.connect('destroy', () => {
                    untrackSource(source);
                    sendSync();
                }),
            ].filter(Boolean);
            sourceSignals.set(source, ids);
        }
        const existing = Array.isArray(source.notifications) ? source.notifications : [];
        for (const notification of existing)
            trackNotification(source, notification, emitIncoming);
    }

    function setup(env) {
        if (destroyed)
            return;
        const Main = env.Main ?? env;
        const Gio = env.Gio ?? null;

        mainRef = Main;
        trayRef = env.messageTray ?? Main?.messageTray ?? null;

        if (env.desktopSettings) {
            desktopSettings = env.desktopSettings;
        } else if (Gio?.Settings) {
            try {
                desktopSettings = new Gio.Settings({schema_id: DESKTOP_NOTIFICATIONS_SCHEMA});
            } catch (e) {
                log?.debug?.(`desktop notifications schema unavailable: ${e?.message ?? e}`);
            }
        }

        if (desktopSettings?.get_boolean)
            dnd = !desktopSettings.get_boolean('show-banners');

        trackSignal(desktopSettings, 'changed::show-banners', () => {
            dnd = !desktopSettings.get_boolean('show-banners');
            sendConfig();
        });

        const onConfigChanged = () => {
            enabled = settings?.get_boolean?.('notifications-enabled') ?? DEFAULT_ENABLED;
            bannerPreview = settings?.get_boolean?.('notifications-banner-preview') ?? DEFAULT_BANNER_PREVIEW;
            maxItems = normalizeMaxItems(settings?.get_int?.('notifications-max-items'));
            syncNativeBannerSuppression();
            sendConfig();
            sendSync();
        };
        trackSignal(settings, 'changed::notifications-enabled', onConfigChanged);
        trackSignal(settings, 'changed::notifications-banner-preview', onConfigChanged);
        trackSignal(settings, 'changed::notifications-max-items', onConfigChanged);

        const onLockChange = () => sendSync();
        trackSignal(Main?.sessionMode, 'updated', onLockChange);
        trackSignal(Main?.screenShield, 'active-changed', onLockChange);

        if (trayRef) {
            const sources = typeof trayRef.getSources === 'function' ? trayRef.getSources() : [];
            for (const source of sources)
                watchSource(source, false);
            trackSignal(trayRef, 'source-added', (_tray, source) => {
                watchSource(source, true);
                if (Array.isArray(source?.notifications) && source.notifications.length > 0)
                    sendSync();
            });
            trackSignal(trayRef, 'source-removed', (_tray, source) => {
                untrackSource(source);
                sendSync();
            });
        }

        syncNativeBannerSuppression();
        sendConfig();
        sendSync();
    }

    async function initAsync() {
        const [gioMod, Main] = await Promise.all([
            import('gi://Gio'),
            import('resource:///org/gnome/shell/ui/main.js'),
        ]);
        if (destroyed)
            return;
        setup({Gio: gioMod.default ?? gioMod, Main});
    }

    if (shell !== null) {
        setup(shell);
    } else {
        initAsync().catch(e => {
            log?.debug?.(`notifications init skipped: ${e?.message ?? e}`);
        });
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || typeof msg.t !== 'string')
                return;
            if (msg.t === 'notifications.activate') {
                const entry = idToEntry.get(msg.id);
                if (entry?.notification) {
                    activatedCount += 1;
                    try {
                        entry.notification.activate?.();
                    } catch (e) {
                        log?.debug?.(`activate notification failed: ${e?.message ?? e}`);
                    }
                    send({t: 'close', reason: 'click'});
                }
            } else if (msg.t === 'notifications.dismiss') {
                const entry = idToEntry.get(msg.id);
                if (entry?.notification) {
                    dismissedCount += 1;
                    try {
                        entry.notification.destroy?.(NOTIFICATION_DESTROYED_DISMISSED);
                    } catch (e) {
                        log?.debug?.(`dismiss notification failed: ${e?.message ?? e}`);
                    }
                }
            } else if (msg.t === 'notifications.clear') {
                for (const [, entry] of [...idToEntry.entries()]) {
                    if (entry.notification && !entry.notification.resident) {
                        dismissedCount += 1;
                        try {
                            entry.notification.destroy?.(NOTIFICATION_DESTROYED_DISMISSED);
                        } catch (e) {
                            log?.debug?.(`clear notification failed: ${e?.message ?? e}`);
                        }
                    }
                }
            } else if (msg.t === 'notifications.set_dnd') {
                const nextDnd = Boolean(msg.dnd);
                dnd = nextDnd;
                desktopSettings?.set_boolean?.('show-banners', !nextDnd);
            }
        },

        onClientReady() {
            if (destroyed)
                return;
            sendConfig();
            sendSync();
        },

        stats() {
            return {
                activeCount: idToEntry.size,
                incomingCount,
                activatedCount,
                dismissedCount,
                dnd,
            };
        },

        destroy() {
            if (destroyed)
                return;
            destroyed = true;
            syncNativeBannerSuppression();
            for (const [obj, id] of trackedSignals) {
                try {
                    obj?.disconnect?.(id);
                } catch {
                    // Bỏ qua nếu đối tượng đã bị huỷ.
                }
            }
            trackedSignals.length = 0;

            for (const source of [...sourceSignals.keys()])
                untrackSource(source);
            for (const notification of [...notifSignals.keys()])
                untrackNotification(notification);
            idToEntry.clear();
            desktopSettings = null;
            trayRef = null;
            mainRef = null;
        },
    };
}
