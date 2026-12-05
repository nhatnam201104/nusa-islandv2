// Kiểm router feature phía extension (nền chung T8): định tuyến theo tiền tố,
// chuyển tiếp media.* tới lockscreen, tiền tố lạ -> log, lỗi ở một feature không làm hỏng feature khác,
// onClientReady theo thứ tự tạo, destroy theo thứ tự ngược.

import assert from 'node:assert/strict';
import test from 'node:test';

import {createFeatureRouter} from '../../extension/featureRouter.js';

function makeLog() {
    const entries = [];
    const push = level => msg => entries.push([level, msg]);
    return {
        entries,
        log: {debug: push('debug'), info: push('info'), warn: push('warn'), error: push('error')},
    };
}

function stubFeature(prefix, {watches = [], events = [], throwOn = null} = {}) {
    return {
        PREFIX: prefix,
        WATCHES: watches,
        create({send, log, settings}) {
            events.push(`create:${prefix}:${settings?.tag ?? 'none'}`);
            if (throwOn === 'create')
                throw new Error(`boom in create ${prefix}`);
            return {
                ping: () => `${prefix}-ok`,
                onMessage(msg) {
                    events.push(`msg:${prefix}:${msg.t}`);
                    if (throwOn === 'onMessage')
                        throw new Error(`boom in msg ${prefix}`);
                    if (msg.reply)
                        send({t: `${prefix}.ack`});
                    if (msg.doLog)
                        log.info('noted');
                },
                onClientReady() {
                    events.push(`ready:${prefix}`);
                    if (throwOn === 'onClientReady')
                        throw new Error(`boom in ready ${prefix}`);
                },
                destroy() {
                    events.push(`destroy:${prefix}`);
                    if (throwOn === 'destroy')
                        throw new Error(`boom in destroy ${prefix}`);
                },
            };
        },
    };
}

test('routes prefixed messages to matching feature and watchers, leaves core messages alone', () => {
    const events = [];
    const sent = [];
    const {entries, log} = makeLog();
    const router = createFeatureRouter(
        [
            stubFeature('media', {events}),
            stubFeature('system', {events}),
            stubFeature('lockscreen', {watches: ['media'], events}),
        ],
        {send: m => sent.push(m), log, settings: {tag: 's1'}},
    );

    assert.equal(router.route({t: 'state', expanded: true, view: 'home'}), false);
    assert.equal(router.route({t: 'media.state', reply: true, doLog: true}), true);
    assert.equal(router.route({t: 'system.osd'}), true);

    assert.deepEqual(events, [
        'create:media:s1',
        'create:system:s1',
        'create:lockscreen:s1',
        'msg:media:media.state',
        'msg:lockscreen:media.state',
        'msg:system:system.osd',
    ]);
    assert.deepEqual(sent, [{t: 'media.ack'}, {t: 'lockscreen.ack'}]);
    assert.deepEqual(entries, [['info', 'media: noted'], ['info', 'lockscreen: noted']]);
    assert.equal(router.get('media')?.ping(), 'media-ok');
    assert.equal(router.get('missing'), null);
});

test('unknown prefix or malformed tag logs a warning and is consumed', () => {
    const {entries, log} = makeLog();
    const router = createFeatureRouter([stubFeature('media')], {send: () => {}, log, settings: null});

    assert.equal(router.route({t: 'unknown.ping'}), true);
    assert.equal(router.route({t: '.bad'}), true);
    assert.equal(router.route({t: 'media.'}), true);
    assert.equal(entries.length, 3);
    assert.ok(entries.every(([level]) => level === 'warn'));
    assert.match(entries[0][1], /unknown/);
});

test('error thrown in one feature does not block others in create, route, ready, or destroy', () => {
    const events = [];
    const {entries, log} = makeLog();
    const router = createFeatureRouter(
        [
            stubFeature('broken', {events, throwOn: 'create'}),
            stubFeature('media', {events, throwOn: 'onMessage'}),
            stubFeature('lockscreen', {watches: ['media'], events, throwOn: 'onClientReady'}),
            stubFeature('system', {events, throwOn: 'destroy'}),
            stubFeature('clipboard', {events}),
        ],
        {send: () => {}, log, settings: null},
    );

    assert.equal(router.route({t: 'media.state'}), true);
    router.onClientReady();
    router.destroy();
    router.destroy(); // gọi lại lần hai không lỗi

    assert.deepEqual(events, [
        'create:broken:none',
        'create:media:none',
        'create:lockscreen:none',
        'create:system:none',
        'create:clipboard:none',
        'msg:media:media.state',
        'msg:lockscreen:media.state',
        'ready:media',
        'ready:lockscreen',
        'ready:system',
        'ready:clipboard',
        'destroy:clipboard',
        'destroy:system',
        'destroy:lockscreen',
        'destroy:media',
    ]);
    const errors = entries.filter(([level]) => level === 'error');
    assert.equal(errors.length, 4);
});
