// Luật ẩn/hiện notch 2 bước chống di chuột nhầm (quyết định 10). Chạy: node --test tests/unit
import {test} from 'node:test';
import assert from 'node:assert/strict';

import {
    INITIAL_STATE,
    TOP_HOVER_WIDTH,
    canStartExpand,
    isInTopCenterStrip,
    isPointInRect,
    normalizeConfig,
    reduce,
} from '../../extension/revealPolicy.js';

const CONFIG = Object.freeze({
    hideDelayMs: 1000,
    cooldownMs: 500,
    hoverExpand: true,
    hoverRevealDelayMs: 250,
    hoverExpandDelayMs: 500,
});

// Áp lần lượt các sự kiện, gom mọi action.
function run(events, state = INITIAL_STATE, config = CONFIG) {
    return events.reduce(({state: s, actions}, event) => {
        const next = reduce(s, event, config);
        return {state: next.state, actions: [...actions, ...next.actions]};
    }, {state, actions: []});
}

const reveal = (on, reason) => ({type: 'reveal', on, reason});
const openHover = {type: 'open', reason: 'hover'};
const startHide = {type: 'startHideTimer', ms: CONFIG.hideDelayMs};
const cancelHide = {type: 'cancelHideTimer'};
const startReveal = {type: 'startRevealTimer', ms: CONFIG.hoverRevealDelayMs};
const cancelReveal = {type: 'cancelRevealTimer'};
const startExpand = {type: 'startExpandTimer', ms: CONFIG.hoverExpandDelayMs};
const cancelExpand = {type: 'cancelExpandTimer'};

test('normalizeConfig fills backward-compatible defaults', () => {
    assert.deepEqual(normalizeConfig({hideDelayMs: 800, cooldownMs: 300}), {
        hideDelayMs: 800,
        cooldownMs: 300,
        hoverExpand: true,
        hoverRevealDelayMs: 250,
        hoverExpandDelayMs: 500,
    });
    assert.deepEqual(normalizeConfig({hoverExpand: false, hoverRevealDelayMs: 0, hoverExpandDelayMs: 100}), {
        hideDelayMs: 1000,
        cooldownMs: 500,
        hoverExpand: false,
        hoverRevealDelayMs: 0,
        hoverExpandDelayMs: 100,
    });
});

test('isPointInRect checks bounds half-open and handles invalid input', () => {
    const rect = {x: 820, y: 4, w: 275, h: 32};
    assert.equal(isPointInRect(820, 4, rect), true);
    assert.equal(isPointInRect(1094, 35, rect), true);
    assert.equal(isPointInRect(1095, 4, rect), false);
    assert.equal(isPointInRect(820, 36, rect), false);
    assert.equal(isPointInRect(819, 10, rect), false);
    assert.equal(isPointInRect(820, 10, null), false);
    assert.equal(isPointInRect(Number.NaN, 10, rect), false);
});

test('isInTopCenterStrip computes centered top strip on any monitor', () => {
    const monitor = {x: 1920, y: 100, width: 1920, height: 1080};
    // x1 = 1920 + Math.round((1920 - 290) / 2) = 1920 + 815 = 2735, x2 = 3025
    assert.equal(TOP_HOVER_WIDTH, 290);
    assert.equal(isInTopCenterStrip(2735, 100, monitor, 32), true);
    assert.equal(isInTopCenterStrip(3024, 131, monitor, 32), true);
    assert.equal(isInTopCenterStrip(2734, 105, monitor, 32), false);
    assert.equal(isInTopCenterStrip(3025, 105, monitor, 32), false);
    assert.equal(isInTopCenterStrip(2800, 132, monitor, 32), false);
    // panelHeight < 4 được nâng tối thiểu lên 4 px
    assert.equal(isInTopCenterStrip(2800, 103, monitor, 0), true);
    assert.equal(isInTopCenterStrip(2800, 104, monitor, 0), false);
    assert.equal(isInTopCenterStrip(2800, 100, null, 32), false);
});

test('edge push reveals collapsed notch and arms hide timer', () => {
    const {state, actions} = run([{type: 'edge', now: 0}]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [cancelReveal, cancelExpand, reveal(true, 'edge'), startHide]);
});

test('second edge push while revealed does nothing', () => {
    const {actions} = run([{type: 'edge', now: 0}, {type: 'edge', now: 10}]);
    assert.deepEqual(actions, [cancelReveal, cancelExpand, reveal(true, 'edge'), startHide]);
});

test('hover cancels hide timer, arms expand timer, and leaving re-arms hide timer', () => {
    const {actions} = run([
        {type: 'edge', now: 0},
        {type: 'hover', on: true},
        {type: 'hover', on: false},
    ]);
    assert.deepEqual(actions, [
        cancelReveal, cancelExpand, reveal(true, 'edge'), startHide,
        cancelHide, startExpand,
        cancelExpand, startHide,
    ]);
});

test('Step 1 topHover reveals after dwell and repeated motion does not reset timer', () => {
    const entered = run([
        {type: 'topHover', on: true, now: 100},
        {type: 'topHover', on: true, now: 150},
        {type: 'topHover', on: true, now: 200},
    ]);
    assert.equal(entered.state.topHovering, true);
    assert.equal(entered.state.revealed, false);
    assert.deepEqual(entered.actions, [startReveal]);

    const timedOut = run([{type: 'topHoverTimeout', now: 350}], entered.state);
    assert.equal(timedOut.state.revealed, true);
    assert.equal(timedOut.state.reason, 'hover');
    assert.equal(timedOut.state.topHovering, false);
    assert.deepEqual(timedOut.actions, [cancelReveal, cancelExpand, reveal(true, 'hover'), startHide]);
});

test('Step 1 leaving strip cancels reveal timer and ignores stale timeout', () => {
    const left = run([
        {type: 'topHover', on: true, now: 100},
        {type: 'topHover', on: false, now: 180},
        {type: 'topHoverTimeout', now: 350},
    ]);
    assert.equal(left.state.topHovering, false);
    assert.equal(left.state.revealed, false);
    assert.deepEqual(left.actions, [startReveal, cancelReveal]);
});

test('Step 1 with zero delay reveals immediately and respects cooldown', () => {
    const zeroCfg = {...CONFIG, hoverRevealDelayMs: 0};
    const imm = run([{type: 'topHover', on: true, now: 0}], INITIAL_STATE, zeroCfg);
    assert.equal(imm.state.revealed, true);
    assert.equal(imm.state.reason, 'hover');
    assert.deepEqual(imm.actions, [cancelReveal, cancelExpand, reveal(true, 'hover'), startHide]);

    const hidden = run([{type: 'hideTimeout', now: 1000}], imm.state, zeroCfg);
    assert.equal(hidden.state.revealed, false);
    assert.equal(hidden.state.topHovering, false);
    const blocked = run([{type: 'topHover', on: true, now: 1200}], hidden.state, zeroCfg);
    assert.equal(blocked.state.revealed, false);
    assert.deepEqual(blocked.actions, []);
});

test('Step 1 timer is cancelled by edge, panel, visible(false), and reset on conceal', () => {
    const byEdge = run([{type: 'topHover', on: true, now: 0}, {type: 'edge', now: 100}]);
    assert.deepEqual(byEdge.actions, [startReveal, cancelReveal, cancelExpand, reveal(true, 'edge'), startHide]);
    assert.equal(byEdge.state.topHovering, false);

    const byPanel = run([{type: 'topHover', on: true, now: 0}, {type: 'panel', shown: true, now: 100}]);
    assert.deepEqual(byPanel.actions, [startReveal, cancelReveal, reveal(true, 'panel')]);
    assert.equal(byPanel.state.topHovering, false);

    const byHideLayer = run([{type: 'topHover', on: true, now: 0}, {type: 'visible', on: false}]);
    assert.deepEqual(byHideLayer.actions, [startReveal, cancelReveal, cancelExpand]);
    assert.equal(byHideLayer.state.topHovering, false);
});

test('Step 2 expands after dwell, respects hoverExpand=false and zero delay', () => {
    const hovered = run([{type: 'edge', now: 0}, {type: 'hover', on: true}]);
    assert.equal(canStartExpand(hovered.state, CONFIG), true);
    const opened = run([{type: 'expandTimeout', now: 500}], hovered.state);
    assert.deepEqual(opened.actions, [openHover]);

    const disabledCfg = {...CONFIG, hoverExpand: false};
    const noExpand = run([{type: 'edge', now: 0}, {type: 'hover', on: true}], INITIAL_STATE, disabledCfg);
    assert.deepEqual(noExpand.actions, [cancelReveal, cancelExpand, reveal(true, 'edge'), startHide, cancelHide]);
    assert.deepEqual(run([{type: 'expandTimeout', now: 500}], noExpand.state, disabledCfg).actions, []);

    const zeroCfg = {...CONFIG, hoverExpandDelayMs: 0};
    const imm = run([{type: 'edge', now: 0}, {type: 'hover', on: true}], INITIAL_STATE, zeroCfg);
    assert.deepEqual(imm.actions.at(-1), openHover);
});

test('collapsing sets expandBlocked until hover(false), conceal, or clientRestarted', () => {
    const collapsedInside = run([
        {type: 'edge', now: 0},
        {type: 'hover', on: true},
        {type: 'expanded', on: true},
        {type: 'expanded', on: false},
    ]);
    assert.equal(collapsedInside.state.expandBlocked, true);
    assert.equal(canStartExpand(collapsedInside.state, CONFIG), false);
    assert.deepEqual(collapsedInside.actions.slice(-2), [cancelExpand, cancelHide]);
    assert.deepEqual(run([{type: 'expandTimeout', now: 999}], collapsedInside.state).actions, []);

    // Rời chuột rồi quay lại mới xoá expandBlocked
    const leftAndBack = run([{type: 'hover', on: false}, {type: 'hover', on: true}], collapsedInside.state);
    assert.equal(leftAndBack.state.expandBlocked, false);
    assert.deepEqual(leftAndBack.actions, [cancelExpand, startHide, cancelHide, startExpand]);

    // Hoặc visible(false) xoá expandBlocked
    const hidden = run([{type: 'visible', on: false}], collapsedInside.state);
    assert.equal(hidden.state.expandBlocked, false);

    // Hoặc clientRestarted xoá expandBlocked
    const restarted = run([{type: 'clientRestarted'}], collapsedInside.state);
    assert.equal(restarted.state.expandBlocked, false);
});

test('expanded(true) directly from Hidden syncs revealed without emitting reveal', () => {
    const {state, actions} = run([
        {type: 'topHover', on: true, now: 10},
        {type: 'expanded', on: true},
    ]);
    assert.equal(state.revealed, true);
    assert.equal(state.reason, 'key');
    assert.equal(state.expanded, true);
    assert.equal(state.topHovering, false);
    assert.equal(state.expandBlocked, false);
    assert.deepEqual(actions, [startReveal, cancelReveal, cancelExpand, cancelHide]);

    // Sau đó thu gọn khi con trỏ ở ngoài sẽ đếm giờ ẩn bình thường
    const afterClose = run([{type: 'expanded', on: false}], state);
    assert.deepEqual(afterClose.actions, [cancelExpand, startHide]);
});

test('configChanged toggles Step 2 expand timer live', () => {
    const hovered = run([{type: 'edge', now: 0}, {type: 'hover', on: true}]).state;
    const disabled = reduce(hovered, {type: 'configChanged', prevConfig: CONFIG}, {...CONFIG, hoverExpand: false});
    assert.deepEqual(disabled.actions, [cancelExpand]);

    const reenabled = reduce(
        hovered,
        {type: 'configChanged', prevConfig: {...CONFIG, hoverExpand: false}},
        CONFIG
    );
    assert.deepEqual(reenabled.actions, [startExpand]);
});

test('hide timeout conceals and starts cooldown', () => {
    const {state, actions} = run([{type: 'edge', now: 0}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions.at(-1), reveal(false, 'edge'));
    assert.deepEqual(run([{type: 'edge', now: 1499}], state).actions, [], 'inside cooldown');
    assert.deepEqual(run([{type: 'edge', now: 1500}], state).actions, [
        cancelReveal, cancelExpand, reveal(true, 'edge'), startHide,
    ]);
});

test('stale hide timeout is ignored while hovered or expanded', () => {
    const hovered = run([{type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(hovered.state.revealed, true);
    const expanded = run([{type: 'edge', now: 0}, {type: 'expanded', on: true}, {type: 'hideTimeout', now: 1000}]);
    assert.equal(expanded.state.revealed, true);
});

test('collapsing with pointer outside arms hide timer, with pointer inside does not', () => {
    const outside = run([{type: 'edge', now: 0}, {type: 'expanded', on: true}, {type: 'expanded', on: false}]);
    assert.deepEqual(outside.actions, [
        cancelReveal, cancelExpand, reveal(true, 'edge'), startHide,
        cancelReveal, cancelExpand, cancelHide,
        cancelExpand, startHide,
    ]);
    const inside = run([
        {type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'expanded', on: true}, {type: 'expanded', on: false},
    ]);
    assert.deepEqual(inside.actions.slice(-2), [cancelExpand, cancelHide]);
});

test('hidden layer blocks reveal and conceals without cooldown', () => {
    const blocked = run([{type: 'visible', on: false}, {type: 'edge', now: 0}]);
    assert.equal(blocked.state.revealed, false);
    assert.deepEqual(blocked.actions, [cancelReveal, cancelExpand]);

    const {state, actions} = run([{type: 'edge', now: 0}, {type: 'visible', on: false}, {type: 'visible', on: true}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions.slice(4), [cancelReveal, cancelExpand, cancelHide, reveal(false, 'edge')]);
    assert.deepEqual(run([{type: 'edge', now: 10}], state).actions, [
        cancelReveal, cancelExpand, reveal(true, 'edge'), startHide,
    ], 'no cooldown after overview/fullscreen');
});

test('autohidden panel sliding in reveals docked notch and keeps it while shown', () => {
    const {state, actions} = run([
        {type: 'panel', shown: true}, {type: 'hover', on: true}, {type: 'hover', on: false},
    ]);
    assert.equal(state.revealed, true);
    assert.deepEqual(actions, [
        cancelReveal, reveal(true, 'panel'),
        cancelHide, startExpand,
        cancelExpand, cancelHide,
    ]);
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
    assert.deepEqual(later.actions, [cancelExpand, startHide], 'falls back to the hide timer');
});

test('panel shown while layer hidden reveals once layer is back', () => {
    const {state, actions} = run([{type: 'visible', on: false}, {type: 'panel', shown: true}]);
    assert.equal(state.revealed, false);
    assert.deepEqual(actions, [cancelReveal, cancelExpand, cancelReveal]);
    assert.deepEqual(run([{type: 'visible', on: true}], state).actions, [cancelReveal, reveal(true, 'panel')]);
});

test('client restart forgets pointer state and resends reveal', () => {
    const {state} = run([{type: 'edge', now: 0}, {type: 'hover', on: true}, {type: 'expanded', on: true}]);
    const restarted = run([{type: 'clientRestarted'}], state);
    assert.equal(restarted.state.hovered, false);
    assert.equal(restarted.state.expanded, false);
    assert.equal(restarted.state.expandBlocked, false);
    assert.deepEqual(restarted.actions, [cancelReveal, cancelExpand, reveal(true, 'edge'), startHide]);
    assert.deepEqual(run([{type: 'clientRestarted'}]).actions, [cancelReveal, cancelExpand],
        'nothing to resend when concealed');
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
