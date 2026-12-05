// Luật ẩn/hiện notch (quyết định 10). Chạy: node --test tests/unit
import {test} from 'node:test';
import assert from 'node:assert/strict';

import {INITIAL_STATE, reduce} from '../../extension/revealPolicy.js';

const CONFIG = Object.freeze({hideDelayMs: 1000, cooldownMs: 500});

// Áp lần lượt các sự kiện, gom mọi action.
function run(events, state = INITIAL_STATE) {
    return events.reduce(({state: s, actions}, event) => {
        const next = reduce(s, event, CONFIG);
        return {state: next.state, actions: [...actions, ...next.actions]};
    }, {state, actions: []});
}

const reveal = (on, reason) => ({type: 'reveal', on, reason});
const startHide = {type: 'startHideTimer', ms: CONFIG.hideDelayMs};
const cancelHide = {type: 'cancelHideTimer'};

test('edge push reveals collapsed notch and arms hide timer', () => {
    const {state, actions} = run([{type: 'edge', now: 0}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [reveal(true, 'edge'), startHide]);
});

test('second edge push while revealed does nothing', () => {
    const {actions} = run([{type: 'edge', now: 0}, {type: 'edge', now: 10}]);
    assert.deepEqual(actions, [reveal(true, 'edge'), startHide]);
});

test('hover cancels hide timer, leaving re-arms it', () => {
    const {actions} = run([
        {type: 'edge', now: 0},
        {type: 'hover', on: true},
        {type: 'hover', on: false},
    ]);
    assert.deepEqual(actions, [reveal(true, 'edge'), startHide, cancelHide, startHide]);
});

test('hide timeout conceals and starts cooldown', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions.at(-1), reveal(false, 'edge'));
    assert.deepEqual(run([{type: 'edge', now: 1499}], state).actions, [], 'inside cooldown');
    assert.deepEqual(run([{type: 'edge', now: 1500}], state).actions, [reveal(true, 'edge'), startHide]);
});

test('stale hide timeout is ignored while hovered or expanded', () => {
    const hovered = run([{type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(hovered.state.revealed, true);
    const expanded = run([{type: 'edge', now: 0}, {type: 'expanded', on: true}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(expanded.state.revealed, true);
});

test('collapsing with pointer outside arms hide timer, with pointer inside does not', () => {
    const outside = run([{type: 'edge', now: 0}, {type: 'expanded', on: true}, {type: 'expanded', on: false}]);
    assert.deepEqual(outside.actions, [reveal(true, 'edge'), startHide, cancelHide, startHide]);
    const inside = run([
        {type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'expanded', on: true}, {type: 'expanded', on: false},
    ]);
    assert.deepEqual(inside.actions.at(-1), cancelHide);
});

test('hidden layer blocks reveal and conceals without cooldown', () => {
    const blocked = run([{type: 'visible', on: false}, {type: 'edge', now: 0}]);
    assert.equal(blocked.state.revealed, false);
    assert.deepEqual(blocked.actions, []);

    const {state, actions} = run([{type: 'edge', now: 0}, {type: 'visible', on: false}, {type: 'visible', on: true}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions.slice(2), [cancelHide, reveal(false, 'edge')]);
    assert.deepEqual(run([{type: 'edge', now: 10}], state).actions, [reveal(true, 'edge'), startHide],
        'no cooldown after overview/fullscreen');
});

test('autohidden panel sliding in reveals docked notch and keeps it while shown', () => {
    const {state, actions} = run([
        {type: 'panel', shown: true}, {type: 'hover', on: true}, {type: 'hover', on: false},
    ]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [reveal(true, 'panel'), cancelHide, cancelHide]);
});

test('panel sliding away conceals unless the user is on the notch', () => {
    const away = run([{type: 'panel', shown: true}, {type: 'panel', shown: false, now: 100}]);
    assert.equal(away.state.revealed, false);
    assert.deepEqual(away.actions.at(-1), reveal(false, 'panel'));

    const busy = run([
        {type: 'panel', shown: true}, {type: 'expanded', on: true}, {type: 'panel', shown: false, now: 100},
    ]);
    assert.equal(busy.state.revealed, true);
    const later = run([{type: 'expanded', on: false}], busy.state);
    assert.deepEqual(later.actions, [startHide], 'falls back to the hide timer');
});

test('panel shown while layer hidden reveals once layer is back', () => {
    const {state, actions} = run([{type: 'visible', on: false}, {type: 'panel', shown: true}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions, []);
    assert.deepEqual(run([{type: 'visible', on: true}], state).actions, [reveal(true, 'panel')]);
});

test('client restart forgets pointer state and resends reveal', () => {
    const {state} = run([{type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'expanded', on: true}]);
    const restarted = run([{type: 'clientRestarted'}], state);
    assert.equal(restarted.state.hovered, false);
    assert.equal(restarted.state.expanded, false);
    assert.deepEqual(restarted.actions, [reveal(true, 'edge'), startHide]);
    assert.deepEqual(run([{type: 'clientRestarted'}]).actions, [], 'nothing to resend when concealed');
});

test('state is never mutated', () => {
    const before = structuredClone(INITIAL_STATE);
    run([{type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'visible', on: false}]);
    assert.deepEqual(INITIAL_STATE, before);
    assert.ok(Object.isFrozen(INITIAL_STATE));
});

test('unknown event is a no-op', () => {
    const {state, actions} = run([{type: 'bogus'}]);
    assert.equal(state, INITIAL_STATE);
    assert.deepEqual(actions, []);
});
