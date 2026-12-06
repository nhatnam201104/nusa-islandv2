import test from 'node:test';
import assert from 'node:assert/strict';

import {
    DEFAULT_MAX_ITEMS,
    MAX_BODY_BYTES,
    MAX_MAX_ITEMS,
    MIN_MAX_ITEMS,
    PREFIX,
    create,
    extractNotificationIcon,
    mapUrgency,
    normalizeMaxItems,
    serializeNotification,
    stripMarkup,
    truncateUtf8,
} from '../../extension/features/notifications.js';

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
            let count = 0;
            for (const entry of handlers.values()) {
                if (entry.signal === signal)
                    count += 1;
            }
            return count;
        },
    };
}

function createFakeNotification({
    title = 'Alert',
    body = 'Body',
    useBodyMarkup = false,
    iconName = null,
    gicon = null,
    urgency = 1,
    resident = false,
    acknowledged = false,
    unixSec = 1796544000,
    onActivate = () => {},
} = {}) {
    const emitter = createSignalEmitter();
    return {
        ...emitter,
        title,
        body,
        useBodyMarkup,
        iconName,
        gicon,
        urgency,
        resident,
        acknowledged,
        datetime: {to_unix: () => unixSec},
        activated: 0,
        soundPlayed: 0,
        destroyedReasons: [],
        playSound() {
            this.soundPlayed += 1;
        },
        activate() {
            this.activated += 1;
            onActivate(this);
            this.emit('activated');
            if (!this.resident)
                this.destroy(2);
        },
        destroy(reason = 2) {
            this.destroyedReasons.push(reason);
            this.emit('destroy', reason);
        },
    };
}

function createFakeSource(title = 'App', iconNames = ['dialog-information-symbolic']) {
    const emitter = createSignalEmitter();
    return {
        ...emitter,
        title,
        icon: iconNames ? {get_names: () => iconNames} : null,
        notifications: [],
        addNotification(n) {
            this.notifications.push(n);
            this.emit('notification-added', n);
        },
        removeNotification(n, reason = 2) {
            const idx = this.notifications.indexOf(n);
            if (idx >= 0) {
                this.notifications.splice(idx, 1);
                this.emit('notification-removed', n, reason);
            }
        },
    };
}

function createMockEnv({
    enabled = true,
    bannerPreview = true,
    maxItems = 50,
    showBanners = true,
    isLocked = false,
    initialSources = [],
} = {}) {
    const settingsEmitter = createSignalEmitter();
    const bools = new Map([
        ['notifications-enabled', enabled],
        ['notifications-banner-preview', bannerPreview],
    ]);
    const ints = new Map([['notifications-max-items', maxItems]]);
    const settings = {
        get_boolean: k => bools.get(k),
        set_boolean: (k, v) => {
            bools.set(k, v);
            settingsEmitter.emit(`changed::${k}`);
        },
        get_int: k => ints.get(k),
        set_int: (k, v) => {
            ints.set(k, v);
            settingsEmitter.emit(`changed::${k}`);
        },
        connect: settingsEmitter.connect,
        disconnect: settingsEmitter.disconnect,
        listenerCount: settingsEmitter.listenerCount,
    };

    const desktopEmitter = createSignalEmitter();
    let banners = showBanners;
    const desktopSettings = {
        get_boolean: k => (k === 'show-banners' ? banners : true),
        set_boolean: (k, v) => {
            if (k === 'show-banners') {
                banners = Boolean(v);
                desktopEmitter.emit('changed::show-banners');
            }
        },
        connect: desktopEmitter.connect,
        disconnect: desktopEmitter.disconnect,
        listenerCount: desktopEmitter.listenerCount,
    };

    const trayEmitter = createSignalEmitter();
    const sources = [...initialSources];
    const messageTray = {
        ...trayEmitter,
        bannerBlocked: false,
        getSources: () => [...sources],
        addSource(src) {
            sources.push(src);
            trayEmitter.emit('source-added', src);
        },
        removeSource(src) {
            const idx = sources.indexOf(src);
            if (idx >= 0) {
                sources.splice(idx, 1);
                trayEmitter.emit('source-removed', src);
            }
        },
    };

    const sessionMode = {
        ...createSignalEmitter(),
        isLocked,
    };
    const screenShield = {
        ...createSignalEmitter(),
        locked: false,
    };

    const sent = [];
    return {
        sent,
        settings,
        desktopSettings,
        messageTray,
        sessionMode,
        screenShield,
        Main: {messageTray, sessionMode, screenShield},
    };
}

test('pure helpers normalize, strip markup, truncate UTF-8, and extract source.icon', () => {
    assert.equal(PREFIX, 'notifications');
    assert.equal(normalizeMaxItems('bad'), DEFAULT_MAX_ITEMS);
    assert.equal(normalizeMaxItems(3), MIN_MAX_ITEMS);
    assert.equal(normalizeMaxItems(999), MAX_MAX_ITEMS);
    assert.equal(normalizeMaxItems(42.9), 42);

    assert.equal(stripMarkup('<b>Tin</b>\n &amp; <i>nhắn</i>', true), 'Tin & nhắn');
    assert.equal(stripMarkup('<b>raw</b>\n  line', false), '<b>raw</b> line');

    const emojiText = '🔔'.repeat(200);
    const cut = truncateUtf8(emojiText, MAX_BODY_BYTES);
    assert.ok(new TextEncoder().encode(cut).length <= MAX_BODY_BYTES);
    assert.equal(truncateUtf8('abc', 0), '');

    assert.equal(mapUrgency(0), 'low');
    assert.equal(mapUrgency(2), 'high');
    assert.equal(mapUrgency(3), 'critical');
    assert.equal(mapUrgency(99), 'normal');

    const src = createFakeSource('Chat', ['chat-symbolic']);
    const nWithoutIcon = createFakeNotification({title: 'Hello'});
    assert.equal(extractNotificationIcon(nWithoutIcon, src), 'chat-symbolic');

    const serialized = serializeNotification(5, nWithoutIcon, src);
    assert.deepEqual(serialized, {
        id: 5,
        app_name: 'Chat',
        icon: 'chat-symbolic',
        title: 'Hello',
        body: 'Body',
        timestamp_ms: 1796544000 * 1000,
        urgency: 'normal',
        resident: false,
    });
});

test('syncs MessageTray, handles incoming, lock screen privacy, activate/dismiss/clear, and DND two-way', () => {
    const src = createFakeSource('Mail', ['mail-unread-symbolic']);
    const existing = createFakeNotification({title: 'Old mail', body: 'Earlier'});
    src.notifications.push(existing);

    const env = createMockEnv({initialSources: [src]});
    const feat = create({send: m => env.sent.push(m), settings: env.settings, shell: env});

    // Initial config + sync sent + native banner suppressed when bannerPreview is enabled.
    assert.equal(env.messageTray.bannerBlocked, true);
    assert.equal(env.sent[0].t, 'notifications.config');
    assert.equal(env.sent[1].t, 'notifications.sync');
    assert.equal(env.sent[1].items.length, 1);
    assert.equal(env.sent[1].items[0].title, 'Old mail');

    // Incoming notification arrives and is acknowledged so GNOME suppresses duplicate banner.
    const fresh = createFakeNotification({title: 'New mail', body: 'Look!', urgency: 3});
    src.addNotification(fresh);
    const incomingMsg = env.sent.find(m => m.t === 'notifications.incoming');
    assert.ok(incomingMsg);
    assert.equal(incomingMsg.title, 'New mail');
    assert.equal(incomingMsg.urgency, 'critical');
    assert.equal(fresh.acknowledged, true);
    assert.equal(fresh.soundPlayed, 1);

    // Lock screen clears items and suppresses incoming; unlock restores sync.
    env.sent.length = 0;
    env.sessionMode.isLocked = true;
    env.sessionMode.emit('updated');
    assert.deepEqual(env.sent.at(-1), {t: 'notifications.sync', items: []});

    const lockedNotif = createFakeNotification({title: 'Secret'});
    src.addNotification(lockedNotif);
    assert.ok(!env.sent.some(m => m.t === 'notifications.incoming'));

    env.sessionMode.isLocked = false;
    env.sessionMode.emit('updated');
    assert.equal(env.sent.at(-1).t, 'notifications.sync');
    assert.equal(env.sent.at(-1).items.length, 3);

    // Activate notification sends close + triggers notification.activate().
    env.sent.length = 0;
    const freshId = incomingMsg.id;
    feat.onMessage({t: 'notifications.activate', id: freshId});
    assert.equal(fresh.activated, 1);
    assert.ok(env.sent.some(m => m.t === 'close' && m.reason === 'click'));

    // Two-way DND sync with desktop show-banners.
    feat.onMessage({t: 'notifications.set_dnd', dnd: true});
    assert.equal(env.desktopSettings.get_boolean('show-banners'), false);
    assert.equal(feat.stats().dnd, true);

    env.desktopSettings.set_boolean('show-banners', true);
    assert.equal(feat.stats().dnd, false);
    assert.equal(env.sent.at(-1).t, 'notifications.config');
    assert.equal(env.sent.at(-1).dnd, false);

    // Resident notification survives clear; non-resident is dismissed.
    const residentNotif = createFakeNotification({title: 'Keep', resident: true});
    src.addNotification(residentNotif);
    feat.onMessage({t: 'notifications.clear'});
    assert.equal(residentNotif.destroyedReasons.length, 0);
    assert.equal(existing.destroyedReasons[0], 2);

    // Toggling banner-preview off restores native GNOME banner and avoids acknowledging.
    env.settings.set_boolean('notifications-banner-preview', false);
    assert.equal(env.messageTray.bannerBlocked, false);
    const nativeBannerNotif = createFakeNotification({title: 'Native banner', body: 'Kept unack'});
    src.addNotification(nativeBannerNotif);
    assert.equal(nativeBannerNotif.acknowledged, false);
    assert.equal(nativeBannerNotif.soundPlayed, 0);

    env.settings.set_boolean('notifications-banner-preview', true);
    assert.equal(env.messageTray.bannerBlocked, true);

    feat.destroy();
    assert.equal(env.messageTray.bannerBlocked, false);
});

test('20 create/destroy cycles leak zero signals', () => {
    const src = createFakeSource('App');
    const n = createFakeNotification({title: 'Ping'});
    src.notifications.push(n);
    const env = createMockEnv({initialSources: [src]});

    for (let i = 0; i < 20; i++) {
        const feat = create({send: () => {}, settings: env.settings, shell: env});
        feat.destroy();
    }

    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(env.desktopSettings.listenerCount(), 0);
    assert.equal(env.messageTray.listenerCount(), 0);
    assert.equal(env.sessionMode.listenerCount(), 0);
    assert.equal(env.screenShield.listenerCount(), 0);
    assert.equal(src.listenerCount(), 0);
    assert.equal(n.listenerCount(), 0);
});
