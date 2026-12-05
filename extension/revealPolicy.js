// Luật ẩn/hiện dạng thu gọn khi nhàn rỗi (quyết định 10). Thuần dữ liệu, không import gi://, để test
// bằng `node --test tests/unit`. `revealController.js` nối nó với timer và tiến trình notch.
//
// - Đẩy chuột vào mép trên (rào áp lực) thì hiện, trừ khi layer đang ẩn hoặc còn trong cooldown.
// - Thanh `hidetopbar` trượt xuống thì hiện dạng ghép giữa thanh, giữ tới khi thanh trượt đi.
// - Con trỏ rời notch (và notch không mở rộng) thì sau `hideDelayMs` ẩn lại, rồi `cooldownMs` không
//   nhận kích hoạt từ mép trên.
// - Layer bị ẩn (overview, fullscreen) thì ẩn luôn, không cooldown.
// - Tiến trình báo có activity (nhạc, OSD…) thì tự hiện, không xét cooldown, không đếm giờ ẩn. Hết
//   activity thì quay về luật đếm giờ: ẩn sau `hideDelayMs` nếu con trỏ không ở trên notch (quyết định 10e).

export const INITIAL_STATE = Object.freeze({
    revealed: false,
    reason: null,
    hovered: false,
    expanded: false,
    panelShown: false,
    visible: true,
    activity: false,
    cooldownUntil: 0,
});

const START_HIDE = 'startHideTimer';
const CANCEL_HIDE = {type: 'cancelHideTimer'};

/**
 * @param {object} state trạng thái hiện tại (bất biến)
 * @param {object} event `{type, ...}`: edge, panel, hover, expanded, hideTimeout, visible, activity,
 *   clientRestarted
 * @param {{hideDelayMs: number, cooldownMs: number}} config
 * @returns {{state: object, actions: object[]}} actions: reveal, startHideTimer, cancelHideTimer
 */
export function reduce(state, event, config) {
    const handler = HANDLERS[event?.type];
    return handler ? handler(state, event, config) : {state, actions: []};
}

const HANDLERS = {
    edge(state, {now}, config) {
        if (!state.visible || state.revealed || now < state.cooldownUntil)
            return {state, actions: []};
        return revealed(state, 'edge', config);
    },

    panel(state, {shown, now}, config) {
        const next = update(state, {panelShown: shown});
        if (shown) {
            if (next.revealed)
                return {state: next, actions: [timerAction(next, config)]};
            if (!next.visible)
                return {state: next, actions: []};
            return {state: update(next, {revealed: true, reason: 'panel'}), actions: [reveal(true, 'panel')]};
        }
        if (!next.revealed || next.hovered || next.expanded || next.activity)
            return {state: next, actions: []};
        return concealed(next, now + config.cooldownMs);
    },

    hover(state, {on}, config) {
        const next = update(state, {hovered: on});
        return {state: next, actions: [timerAction(next, config)]};
    },

    expanded(state, {on}, config) {
        const next = update(state, {expanded: on});
        return {state: next, actions: [timerAction(next, config)]};
    },

    hideTimeout(state, {now}, config) {
        if (!state.revealed || !shouldHideLater(state))
            return {state, actions: []};
        return concealed(state, now + config.cooldownMs);
    },

    visible(state, {on}, config) {
        const next = update(state, {visible: on});
        if (!on)
            return next.revealed ? concealed(next, next.cooldownUntil) : {state: next, actions: []};
        if (next.revealed)
            return {state: next, actions: []};
        if (next.panelShown)
            return {state: update(next, {revealed: true, reason: 'panel'}), actions: [reveal(true, 'panel')]};
        if (next.activity)
            return revealed(next, 'activity', config);
        return {state: next, actions: []};
    },

    activity(state, {on}, config) {
        const next = update(state, {activity: on});
        if (!on) {
            const actions = next.revealed && shouldHideLater(next) ? [startHide(config)] : [];
            return {state: next, actions};
        }
        if (next.revealed)
            return {state: next, actions: [CANCEL_HIDE]};
        if (!next.visible)
            return {state: next, actions: []};
        return revealed(next, 'activity', config);
    },

    clientRestarted(state, _event, config) {
        // Tiến trình mới chưa biết activity nào: nó báo lại sau `ready` (nền chung T3).
        const next = update(state, {hovered: false, expanded: false, activity: false});
        if (!next.revealed)
            return {state: next, actions: []};
        return revealed(update(next, {revealed: false}), next.reason, config);
    },
};

function update(state, changes) {
    return Object.freeze({...state, ...changes});
}

function reveal(on, reason) {
    return {type: 'reveal', on, reason};
}

// Đang ghép trong thanh hidetopbar thì thanh quyết định; có activity thì activity giữ: không đếm giờ.
function shouldHideLater(state) {
    return !state.hovered && !state.expanded && !state.panelShown && !state.activity;
}

function startHide(config) {
    return {type: START_HIDE, ms: config.hideDelayMs};
}

function timerAction(state, config) {
    return state.revealed && shouldHideLater(state) ? startHide(config) : CANCEL_HIDE;
}

function revealed(state, reason, config) {
    const next = update(state, {revealed: true, reason});
    const timer = shouldHideLater(next) ? [startHide(config)] : [];
    return {state: next, actions: [reveal(true, reason), ...timer]};
}

function concealed(state, cooldownUntil) {
    return {
        state: update(state, {revealed: false, cooldownUntil}),
        actions: [CANCEL_HIDE, reveal(false, state.reason)],
    };
}
