// Activity Short (OSD) tự hiện dạng thu gọn, còn Long (nhạc) giữ ẩn mặc định (quyết định 10e).
// Chạy: node --test tests/unit
import {test} from 'node:test';
import assert from 'node:assert/strict';

import {INITIAL_STATE, reduce} from '../../extension/revealPolicy.js';

const CONFIG = Object.freeze({
    hideDelayMs: 1000,
    cooldownMs: 500,
    hoverExpand: true,
    hoverRevealDelayMs: 250,
    hoverExpandDelayMs: 500,
});

function run(events, state = INITIAL_STATE, config = CONFIG) {
    return events.reduce(({state: s, actions}, event) => {
        const next = reduce(s, event, config);
        return {state: next.state, actions: [...actions, ...next.actions]};
    }, {state, actions: []});
}

const reveal = (on, reason) => ({type: 'reveal', on, reason});
const startHide = {type: 'startHideTimer', ms: CONFIG.hideDelayMs};
const cancelHide = {type: 'cancelHideTimer'};
const cancelReveal = {type: 'cancelRevealTimer'};
const startExpand = {type: 'startExpandTimer', ms: CONFIG.hoverExpandDelayMs};
const cancelExpand = {type: 'cancelExpandTimer'};
const shortOn = {type: 'activity', on: true, kind: 'short'};
const longOn = {type: 'activity', on: true, kind: 'long'};
const omittedKindOn = {type: 'activity', on: true};
const off = {type: 'activity', on: false};

test('short activity reveals a concealed notch without a hide timer', () => {
    const {state, actions} = run([shortOn]);
    assert.equal(state.revealed, true);
    assert.equal(state.reason, 'activity');
    assert.equal(state.activity, true);
    assert.equal(state.activityKind, 'short');
    assert.deepEqual(actions, [cancelReveal, cancelExpand, reveal(true, 'activity')]);
});

test('long activity (and omitted kind) stays hidden by default and does not hold notch open', () => {
    for (const ev of [longOn, omittedKindOn]) {
        const {state, actions} = run([ev]);
        assert.equal(state.revealed, false);
        assert.equal(state.activity, false);
        assert.equal(state.activityKind, 'long');
        assert.deepEqual(actions, []);
    }

    // Khi panel trượt đi trong hidetopbar, Long activity vẫn cho ẩn bình thường
    const hidetopbar = run([
        longOn,
        {type: 'panel', shown: true},
        {type: 'panel', shown: false, now: 100},
    ]);
    assert.equal(hidetopbar.state.revealed, false);
    assert.deepEqual(hidetopbar.actions.at(-1), reveal(false, 'panel'));

    // Quay lại visible(true) với Long activity cũng không tự hiện
    const vis = run([{type: 'visible', on: false}, longOn, {type: 'visible', on: true}]);
    assert.equal(vis.state.revealed, false);
});

test('short activity suppresses Step 2 expand while active, then resumes when ending', () => {
    const hoveredShort = run([shortOn, {type: 'hover', on: true}]);
    assert.equal(hoveredShort.state.revealed, true);
    assert.equal(hoveredShort.state.hovered, true);
    assert.deepEqual(hoveredShort.actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
        cancelHide,
    ]);

    // Short -> Long trong khi chuột vẫn đang hover: kích hoạt Step 2 startExpandTimer
    const toLong = run([longOn], hoveredShort.state);
    assert.equal(toLong.state.activity, false);
    assert.equal(toLong.state.activityKind, 'long');
    assert.deepEqual(toLong.actions, [cancelHide, startExpand]);

    // Trường hợp đang không hover: Short -> Long bắt đầu hideTimer
    const unhovered = run([shortOn, longOn]);
    assert.deepEqual(unhovered.actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
        cancelExpand, startHide,
    ]);
    const hidden = run([{type: 'hideTimeout', now: 1000}], unhovered.state);
    assert.equal(hidden.state.revealed, false);
});

test('short activity ignores the edge cooldown', () => {
    const {state} = run([{type: 'edge', now: 0}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.cooldownUntil, 1500);
    assert.deepEqual(run([shortOn], state).actions, [cancelReveal, cancelExpand, reveal(true, 'activity')]);
});

test('short activity on an already revealed notch cancels hide and expand timers and keeps reason', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, shortOn]);
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, reveal(true, 'edge'), startHide,
        cancelHide, cancelExpand,
    ]);
    assert.equal(state.reason, 'edge');
});

test('short activity while the layer is hidden is recorded and shown when it comes back', () => {
    const hidden = run([{type: 'visible', on: false}, shortOn]);
    assert.equal(hidden.state.revealed, false);
    assert.deepEqual(hidden.actions, [cancelReveal, cancelExpand, cancelExpand]);
    assert.deepEqual(run([{type: 'visible', on: true}], hidden.state).actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
    ]);
});

test('layer back with short activity and the panel shown reveals as panel', () => {
    const {actions} = run([
        {type: 'visible', on: false},
        {type: 'panel', shown: true},
        shortOn,
        {type: 'visible', on: true},
    ]);
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, cancelReveal, cancelExpand,
        cancelReveal, reveal(true, 'panel'),
    ]);
});

test('short activity off waits hide-delay before concealing', () => {
    const {state, actions} = run([shortOn, off]);
    assert.equal(state.revealed, true, 'not hidden at once');
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
        cancelExpand, startHide,
    ]);
    const later = run([{type: 'hideTimeout', now: 1000}], state);
    assert.equal(later.state.revealed, false);
    assert.deepEqual(later.actions, [cancelReveal, cancelExpand, cancelHide, reveal(false, 'activity')]);
});

test('short activity off while hovered or expanded leaves hiding to the pointer rules', () => {
    const hovered = run([shortOn, {type: 'hover', on: true}, off]);
    assert.deepEqual(hovered.actions.slice(4), [cancelHide, startExpand], 'starts Step 2 when hovered');
    assert.deepEqual(run([{type: 'hover', on: false}], hovered.state).actions, [cancelExpand, startHide]);

    const expanded = run([shortOn, {type: 'expanded', on: true}, off]);
    assert.deepEqual(expanded.actions.slice(6), [cancelExpand]);
    assert.deepEqual(run([{type: 'expanded', on: false}], expanded.state).actions, [cancelExpand, startHide]);
});

test('hide timeout is ignored while short activity is on', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, shortOn, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions.slice(6), []);
});

test('edge push while shown for short activity does nothing', () => {
    const {actions} = run([shortOn, {type: 'edge', now: 10}]);
    assert.deepEqual(actions, [cancelReveal, cancelExpand, reveal(true, 'activity')]);
});

test('panel sliding away keeps the notch while short activity is on', () => {
    const {state, actions} = run([{type: 'panel', shown: true}, shortOn, {type: 'panel', shown: false, now: 100}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [cancelReveal, reveal(true, 'panel'), cancelHide, cancelExpand]);
    assert.deepEqual(run([off], state).actions, [cancelExpand, startHide], 'falls back to the hide timer');
});

test('client restart forgets activity until the process reports it again', () => {
    const {state, actions} = run([shortOn, {type: 'clientRestarted'}]);
    assert.equal(state.activity, false);
    assert.equal(state.activityKind, null);
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
        cancelReveal, cancelExpand, reveal(true, 'activity'), startHide,
    ]);
    assert.deepEqual(run([shortOn], state).actions, [cancelHide, cancelExpand], 'report after ready cancels the timer');
});

test('activity off with nothing shown does nothing', () => {
    assert.deepEqual(run([off]).actions, []);
});

test('hidden layer conceals a notch shown for short activity', () => {
    const {state, actions} = run([shortOn, {type: 'visible', on: false}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, reveal(true, 'activity'),
        cancelReveal, cancelExpand, cancelHide, reveal(false, 'activity'),
    ]);
});
