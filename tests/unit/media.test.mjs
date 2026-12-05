// Kiểm thử đơn vị cho `extension/features/media.js` (Mốc 2, T11).
// Chạy thuần trên Node (`node --test tests/unit/media.test.mjs`), không phụ thuộc `gi://`.

import assert from 'node:assert/strict';
import test from 'node:test';

import {createFeatureRouter} from '../../extension/featureRouter.js';
import * as media from '../../extension/features/media.js';

function makeLog() {
    const entries = [];
    const push = level => msg => entries.push([level, String(msg)]);
    return {
        entries,
        log: {
            debug: push('debug'),
            info: push('info'),
            warn: push('warn'),
            error: push('error'),
        },
    };
}

function sampleState(overrides = {}) {
    return {
        t: 'media.state',
        player: 'firefox.instance_1_23',
        status: 'playing',
        title: 'Secret Track Title',
        artist: 'Secret Artist Name',
        album: 'Secret Album Name',
        art: '/tmp/art-hash.png',
        length_ms: 215000,
        position_ms: 70000,
        at_ms: 123456789,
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

test('PREFIX là media và latest() khởi tạo bằng null', () => {
    assert.equal(media.PREFIX, 'media');
    const {log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});
    assert.equal(inst.latest(), null);
});

test('onMessage cập nhật latest() khi nhận media.state và bỏ qua tin khác', () => {
    const {log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    inst.onMessage(null);
    inst.onMessage(undefined);
    inst.onMessage({t: 'system.osd', kind: 'volume', level: 0.5});
    inst.onMessage({t: 'media.unknown', foo: 'bar'});
    assert.equal(inst.latest(), null);

    const state = sampleState();
    inst.onMessage(state);
    assert.deepEqual(inst.latest(), state);

    // Đảm bảo sửa object gốc sau đó không làm biến đổi state đã lưu.
    state.title = 'Mutated';
    state.can.next = false;
    assert.equal(inst.latest().title, 'Secret Track Title');
    assert.equal(inst.latest().can.next, true);

    // Tin không phải media.state sau đó không làm mất latest().
    inst.onMessage({t: 'media.ping'});
    assert.equal(inst.latest().player, 'firefox.instance_1_23');
});

test('onMessage xử lý player: null để đặt lại trạng thái không có trình phát', () => {
    const {log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    inst.onMessage(sampleState());
    assert.equal(inst.latest().player, 'firefox.instance_1_23');

    inst.onMessage({t: 'media.state', player: null});
    assert.deepEqual(inst.latest(), {t: 'media.state', player: null});
});

test('onClientReady() đặt latest() về null cho tới khi nhận media.state mới', () => {
    const {log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    inst.onMessage(sampleState());
    assert.notEqual(inst.latest(), null);

    inst.onClientReady();
    assert.equal(inst.latest(), null);

    const fresh = sampleState({status: 'paused', title: 'Fresh Song'});
    inst.onMessage(fresh);
    assert.deepEqual(inst.latest(), fresh);
});

test('destroy() xoá latest() về null', () => {
    const {log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    inst.onMessage(sampleState());
    assert.notEqual(inst.latest(), null);

    inst.destroy();
    assert.equal(inst.latest(), null);
});

test('không bao giờ ghi title hoặc artist ra log ở mức info, warn hoặc error', () => {
    const {entries, log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    const secretTitle = 'Bai Hat Bi Mat 12345';
    const secretArtist = 'Nghe Si Bi Mat 67890';
    const secretAlbum = 'Album Bi Mat';

    inst.onMessage(sampleState({title: secretTitle, artist: secretArtist, album: secretAlbum}));
    inst.onMessage(sampleState({status: 'paused', title: secretTitle, artist: secretArtist, album: secretAlbum}));
    inst.onMessage({t: 'media.state', player: null});
    inst.onClientReady();
    inst.destroy();

    const aboveDebug = entries.filter(([level]) => level === 'info' || level === 'warn' || level === 'error');
    assert.equal(aboveDebug.length, 0);

    for (const [, text] of entries) {
        assert.equal(text.includes(secretTitle), false, 'log không được chứa title');
        assert.equal(text.includes(secretArtist), false, 'log không được chứa artist');
        assert.equal(text.includes(secretAlbum), false, 'log không được chứa album');
    }
});

test('tương thích với createFeatureRouter', () => {
    const {log} = makeLog();
    const router = createFeatureRouter([media], {send: () => {}, log, settings: null});
    const inst = router.get('media');
    assert.notEqual(inst, null);
    assert.equal(inst.latest(), null);

    const state = sampleState();
    assert.equal(router.route(state), true);
    assert.equal(inst.latest().player, state.player);

    router.onClientReady();
    assert.equal(inst.latest(), null);

    router.route(sampleState({status: 'stopped'}));
    assert.equal(inst.latest().status, 'stopped');

    router.destroy();
    assert.equal(inst.latest(), null);
});

test('bảo toàn thông tin ngoại suy tiến độ và không rò rỉ title/artist Unicode dài', () => {
    const {entries, log} = makeLog();
    const inst = media.create({send: () => {}, log, settings: null});

    const unicodeTitle = `🎵 ${'Tên Bài Rất Dài '.repeat(30)}`;
    const unicodeArtist = `Nghệ Sĩ "Đặc Biệt" ${'ế'.repeat(40)}`;
    inst.onMessage(sampleState({
        title: unicodeTitle,
        artist: unicodeArtist,
        position_ms: 42_000,
        at_ms: 9_000_000,
        rate: 1.5,
        can: null,
    }));

    const snap = inst.latest();
    assert.equal(snap.title, unicodeTitle);
    assert.equal(snap.artist, unicodeArtist);
    assert.equal(snap.position_ms, 42_000);
    assert.equal(snap.at_ms, 9_000_000);
    assert.equal(snap.rate, 1.5);
    assert.equal(snap.can, null);

    const aboveDebug = entries.filter(([level]) => level !== 'debug');
    assert.equal(aboveDebug.length, 0);
    for (const [, msg] of entries) {
        assert.equal(msg.includes('Tên Bài'), false);
        assert.equal(msg.includes('Đặc Biệt'), false);
    }
});
