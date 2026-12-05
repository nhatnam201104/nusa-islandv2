// Activity tự hiện dạng thu gọn (quyết định 10e, nền chung T4, Ghi chú T4). Chạy: node --test tests/unit
import {test} from 'node:test';
import assert from 'node:assert/strict';

import {INITIAL_STATE, reduce} from '../../extension/revealPolicy.js';

const CONFIG = Object.freeze({hideDelayMs: 1000, cooldownMs: 500});

function run(events, state = INITIAL_STATE) {
    return events.reduce(({state: s, actions}, event) => {
        const next = reduce(s, event, CONFIG);
        return {state: next.state, actions: [...actions, ...next.actions]};
    }, {state, actions: []});
}

const reveal = (on, reason) => ({type: 'reveal', on, reason});
const startHide = {type: 'startHideTimer', ms: CONFIG.hideDelayMs};
const cancelHide = {type: 'cancelHideTimer'};
const on = {type: 'activity', on: true};
const off = {type: 'activity', on: false};

test('activity reveals a concealed notch without a hide timer', () => {
    const {state, actions} = run([on]);
    assert.equal(state.revealed, true);
    assert.equal(state.reason, 'activity');
    assert.deepEqual(actions, [reveal(true, 'activity')]);
});

test('activity ignores the edge cooldown', () => {
    const {state} = run([{type: 'edge', now: 0}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.cooldownUntil, 1500);
    assert.deepEqual(run([on], state).actions, [reveal(true, 'activity')]);
});

test('activity on an already revealed notch cancels the hide timer and keeps the reason', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, on]);
    assert.deepEqual(actions, [reveal(true, 'edge'), startHide, cancelHide]);
    assert.equal(state.reason, 'edge');
});

test('activity while the layer is hidden is recorded and shown when it comes back', () => {
    const hidden = run([{type: 'visible', on: false}, on]);
    assert.equal(hidden.state.revealed, false);
    assert.deepEqual(hidden.actions, []);
    assert.deepEqual(run([{type: 'visible', on: true}], hidden.state).actions, [reveal(true, 'activity')]);
});

test('layer back with activity and the panel shown reveals as panel', () => {
    const {actions} = run([{type: 'visible', on: false}, {type: 'panel', shown: true}, on, {type: 'visible', on: true}]);
    assert.deepEqual(actions, [reveal(true, 'panel')]);
});

test('activity off waits hide-delay before concealing', () => {
    const {state, actions} = run([on, off]);
    assert.equal(state.revealed, true, 'not hidden at once');
    assert.deepEqual(actions, [reveal(true, 'activity'), startHide]);
    const later = run([{type: 'hideTimeout', now: 1000}], state);
    assert.equal(later.state.revealed, false);
    assert.deepEqual(later.actions, [cancelHide, reveal(false, 'activity')]);
});

test('activity off while hovered or expanded leaves hiding to the pointer rules', () => {
    const hovered = run([on, {type: 'hover', on: true}, off]);
    assert.deepEqual(hovered.actions.slice(2), [], 'nothing on activity off');
    assert.deepEqual(run([{type: 'hover', on: false}], hovered.state).actions, [startHide]);

    const expanded = run([on, {type: 'expanded', on: true}, off]);
    assert.deepEqual(expanded.actions.slice(2), []);
    assert.deepEqual(run([{type: 'expanded', on: false}], expanded.state).actions, [startHide]);
});

test('hide timeout is ignored while activity is on', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, on, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions.slice(3), []);
});

test('edge push while shown for activity does nothing', () => {
    const {actions} = run([on, {type: 'edge', now: 10}]);
    assert.deepEqual(actions, [reveal(true, 'activity')]);
});

test('panel sliding away keeps the notch while activity is on', () => {
    const {state, actions} = run([{type: 'panel', shown: true}, on, {type: 'panel', shown: false, now: 100}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [reveal(true, 'panel'), cancelHide]);
    assert.deepEqual(run([off], state).actions, [startHide], 'falls back to the hide timer');
});

test('client restart forgets activity until the process reports it again', () => {
    const {state, actions} = run([on, {type: 'clientRestarted'}]);
    assert.equal(state.activity, false);
    assert.deepEqual(actions, [reveal(true, 'activity'), reveal(true, 'activity'), startHide]);
    assert.deepEqual(run([on], state).actions, [cancelHide], 'report after ready cancels the timer');
});

test('activity off with nothing shown does nothing', () => {
    assert.deepEqual(run([off]).actions, []);
});

test('hidden layer conceals a notch shown for activity', () => {
    const {state, actions} = run([on, {type: 'visible', on: false}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions, [reveal(true, 'activity'), cancelHide, reveal(false, 'activity')]);
});
