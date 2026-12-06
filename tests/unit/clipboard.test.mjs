import test from 'node:test';
import assert from 'node:assert/strict';

import {
    DEFAULT_MAX_ITEMS,
    MAX_CLIPBOARD_TEXT_BYTES,
    MAX_MAX_ITEMS,
    MIN_MAX_ITEMS,
    PREFIX,
    create,
    normalizeMaxItems,
    shouldCaptureClipboard,
    truncateUtf8,
} from '../../extension/features/clipboard.js';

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

function createMockEnv({enabled = true, maxItems = 200, isLocked = false, shieldLocked = false} = {}) {
    const sent = [];
    const logs = [];

    const settingsEmitter = createSignalEmitter();
    const values = {
        'clipboard-enabled': enabled,
        'clipboard-max-items': maxItems,
    };
    const settings = {
        get_boolean: key => Boolean(values[key]),
        get_int: key => values[key],
        setBool(key, val) {
            values[key] = val;
            settingsEmitter.emit(`changed::${key}`);
        },
        setInt(key, val) {
            values[key] = val;
            settingsEmitter.emit(`changed::${key}`);
        },
        connect: settingsEmitter.connect.bind(settingsEmitter),
        disconnect: settingsEmitter.disconnect.bind(settingsEmitter),
        listenerCount: settingsEmitter.listenerCount.bind(settingsEmitter),
    };

    const selectionEmitter = createSignalEmitter();
    const selection = {
        connect: selectionEmitter.connect.bind(selectionEmitter),
        disconnect: selectionEmitter.disconnect.bind(selectionEmitter),
        emitOwnerChanged(selectionType, source) {
            selectionEmitter.emit('owner-changed', selectionType, source);
        },
        listenerCount: selectionEmitter.listenerCount.bind(selectionEmitter),
        get_mimetypes: () => [],
    };

    const sessionEmitter = createSignalEmitter();
    const sessionMode = {
        isLocked,
        connect: sessionEmitter.connect.bind(sessionEmitter),
        disconnect: sessionEmitter.disconnect.bind(sessionEmitter),
        listenerCount: sessionEmitter.listenerCount.bind(sessionEmitter),
        setLocked(locked) {
            this.isLocked = locked;
            sessionEmitter.emit('updated');
        },
    };

    const shieldEmitter = createSignalEmitter();
    const screenShield = {
        locked: shieldLocked,
        connect: shieldEmitter.connect.bind(shieldEmitter),
        disconnect: shieldEmitter.disconnect.bind(shieldEmitter),
        listenerCount: shieldEmitter.listenerCount.bind(shieldEmitter),
        setLocked(locked) {
            this.locked = locked;
            shieldEmitter.emit('active-changed');
        },
    };

    const pendingGetText = [];
    const setTextCalls = [];
    const clipboard = {
        get_text(_type, cb) {
            pendingGetText.push(cb);
        },
        set_text(type, text) {
            setTextCalls.push({type, text});
        },
        flushNext(text) {
            const cb = pendingGetText.shift();
            if (cb)
                cb(clipboard, text);
        },
        pendingCount() {
            return pendingGetText.length;
        },
    };

    const shell = {
        Meta: {SelectionType: {SELECTION_PRIMARY: 0, SELECTION_CLIPBOARD: 1}},
        St: {ClipboardType: {CLIPBOARD: 0}},
        Main: {sessionMode, screenShield},
        selection,
        clipboard,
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
        settings,
        selection,
        sessionMode,
        screenShield,
        clipboard,
        setTextCalls,
        shell,
        send: msg => sent.push(msg),
        log,
    };
}

test('pure constants, truncateUtf8, and normalizeMaxItems', () => {
    assert.equal(PREFIX, 'clipboard');
    assert.equal(MAX_CLIPBOARD_TEXT_BYTES, 32 * 1024);
    assert.equal(MIN_MAX_ITEMS, 10);
    assert.equal(MAX_MAX_ITEMS, 1000);
    assert.equal(DEFAULT_MAX_ITEMS, 200);

    assert.equal(truncateUtf8(null), '');
    assert.equal(truncateUtf8(''), '');
    assert.equal(truncateUtf8('abc', 0), '');
    assert.equal(truncateUtf8('abc', Number.NaN), '');
    assert.equal(truncateUtf8('hello', 10), 'hello');

    // Cắt ranh giới emoji 4-byte và tiếng Việt không làm rách ký tự.
    const emojiMix = 'á😀é😀';
    const cut6 = truncateUtf8(emojiMix, 6);
    assert.equal(cut6, 'á😀');
    assert.ok(new TextEncoder().encode(cut6).length <= 6);
    assert.equal(truncateUtf8(emojiMix, 5), 'á');

    const big = '😀'.repeat(10_000);
    const capped = truncateUtf8(big);
    assert.ok(new TextEncoder().encode(capped).length <= MAX_CLIPBOARD_TEXT_BYTES);
    assert.ok(!capped.includes('\uFFFD'));

    assert.equal(normalizeMaxItems(undefined), 200);
    assert.equal(normalizeMaxItems(Number.NaN), 200);
    assert.equal(normalizeMaxItems('50'), 200);
    assert.equal(normalizeMaxItems(3), 10);
    assert.equal(normalizeMaxItems(150.8), 150);
    assert.equal(normalizeMaxItems(9999), 1000);
});

test('shouldCaptureClipboard evaluates all guard conditions cleanly', () => {
    assert.deepEqual(shouldCaptureClipboard({enabled: false, text: 'hi'}), {
        capture: false,
        reason: 'disabled',
        clearSuppressed: false,
        truncated: '',
    });
    assert.deepEqual(shouldCaptureClipboard({isLocked: true, text: 'hi'}), {
        capture: false,
        reason: 'locked',
        clearSuppressed: false,
        truncated: '',
    });
    assert.deepEqual(shouldCaptureClipboard({hasOwner: false, text: 'hi'}), {
        capture: false,
        reason: 'no-owner',
        clearSuppressed: false,
        truncated: '',
    });
    assert.deepEqual(shouldCaptureClipboard({isPasswordHint: true, text: 'secret'}), {
        capture: false,
        reason: 'password-hint',
        clearSuppressed: false,
        truncated: '',
    });
    assert.deepEqual(shouldCaptureClipboard({text: '   \n\t '}), {
        capture: false,
        reason: 'empty',
        clearSuppressed: false,
        truncated: '',
    });
    assert.deepEqual(shouldCaptureClipboard({text: 'same', suppressedText: 'same'}), {
        capture: false,
        reason: 'suppressed',
        clearSuppressed: true,
        truncated: 'same',
    });
    assert.deepEqual(shouldCaptureClipboard({text: 'fresh', suppressedText: 'same'}), {
        capture: true,
        reason: 'ok',
        clearSuppressed: false,
        truncated: 'fresh',
    });
});

test('clipboard feature captures SELECTION_CLIPBOARD, suppresses write loops, and ignores PRIMARY/passwords/locks', () => {
    const env = createMockEnv({maxItems: 120});
    const feat = create({
        send: env.send,
        log: env.log,
        settings: env.settings,
        shell: env.shell,
    });

    feat.onClientReady();
    assert.deepEqual(env.sent.shift(), {t: 'clipboard.config', max_items: 120});

    // PRIMARY (0) bị bỏ qua.
    env.selection.emitOwnerChanged(0, {get_mimetypes: () => ['text/plain']});
    assert.equal(env.clipboard.pendingCount(), 0);

    // owner === null bị bỏ qua.
    env.selection.emitOwnerChanged(1, null);
    assert.equal(env.clipboard.pendingCount(), 0);

    // Password manager hint MIME bị bỏ qua ngay.
    env.selection.emitOwnerChanged(1, {
        get_mimetypes: () => ['text/plain', 'x-kde-passwordManagerHint'],
    });
    assert.equal(env.clipboard.pendingCount(), 0);

    // Copy bình thường -> gửi clipboard.copied.
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    assert.equal(env.clipboard.pendingCount(), 1);
    env.clipboard.flushNext('một đoạn văn bản riêng tư');
    assert.deepEqual(env.sent.shift(), {
        t: 'clipboard.copied',
        text: 'một đoạn văn bản riêng tư',
    });

    // Chặn vòng lặp 1 lần khi nhận clipboard.write.
    feat.onMessage({t: 'clipboard.write', text: 'từ lịch sử'});
    assert.equal(env.setTextCalls.length, 1);
    assert.equal(env.setTextCalls[0].text, 'từ lịch sử');
    assert.equal(feat.stats().lastWrittenText, 'từ lịch sử');

    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    env.clipboard.flushNext('từ lịch sử');
    assert.equal(env.sent.length, 0);

    // Lần copy thủ công tiếp theo cùng nội dung phải được ghi nhận lại (chặn 1 lần đã tự xoá).
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    env.clipboard.flushNext('từ lịch sử');
    assert.deepEqual(env.sent.shift(), {t: 'clipboard.copied', text: 'từ lịch sử'});

    // Đổi GSettings clipboard-max-items gửi clipboard.config mới.
    env.settings.setInt('clipboard-max-items', 300);
    assert.deepEqual(env.sent.shift(), {t: 'clipboard.config', max_items: 300});

    // Khoá màn hình -> bỏ qua cả capture lẫn write.
    env.sessionMode.setLocked(true);
    assert.equal(feat.stats().isLocked, true);
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    assert.equal(env.clipboard.pendingCount(), 0);
    feat.onMessage({t: 'clipboard.write', text: 'blocked while locked'});
    assert.equal(env.setTextCalls.length, 1);

    // Mở khoá, tắt clipboard-enabled -> bỏ qua.
    env.sessionMode.setLocked(false);
    env.settings.setBool('clipboard-enabled', false);
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    assert.equal(env.clipboard.pendingCount(), 0);

    // Privacy & log hygiene: không chứa text nhạy cảm và không có mức > debug.
    for (const entry of env.logs) {
        assert.equal(entry.level, 'debug');
        assert.ok(!entry.msg.includes('riêng tư'));
        assert.ok(!entry.msg.includes('lịch sử'));
        assert.ok(!/error|failed/i.test(entry.msg));
    }

    feat.destroy();
    assert.equal(env.selection.listenerCount(), 0);
    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(env.sessionMode.listenerCount(), 0);
    assert.equal(env.screenShield.listenerCount(), 0);
});

test('stale async get_text callbacks are dropped by captureSeq and 20 destroy cycles leak zero signals', () => {
    const env = createMockEnv();
    const feat = create({
        send: env.send,
        log: env.log,
        settings: env.settings,
        shell: env.shell,
    });

    // Bắn 2 sự kiện liên tiếp trước khi callback đầu trả về -> chỉ callback thứ 2 có hiệu lực.
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    env.selection.emitOwnerChanged(1, {get_mimetypes: () => ['text/plain']});
    assert.equal(env.clipboard.pendingCount(), 2);
    env.clipboard.flushNext('stale first');
    env.clipboard.flushNext('fresh second');
    assert.deepEqual(env.sent, [{t: 'clipboard.copied', text: 'fresh second'}]);

    feat.destroy();

    for (let i = 0; i < 20; i++) {
        const loopFeat = create({
            send: env.send,
            log: env.log,
            settings: env.settings,
            shell: env.shell,
        });
        assert.equal(loopFeat.stats().hasSelectionSignal, true);
        loopFeat.destroy();
        assert.equal(loopFeat.stats().hasSelectionSignal, false);
    }

    assert.equal(env.selection.listenerCount(), 0);
    assert.equal(env.settings.listenerCount(), 0);
    assert.equal(env.sessionMode.listenerCount(), 0);
    assert.equal(env.screenShield.listenerCount(), 0);
});
