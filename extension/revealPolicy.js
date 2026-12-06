// Luật ẩn/hiện dạng thu gọn và mở rộng 2 bước chống di chuột nhầm (quyết định 10).
// Thuần dữ liệu, không import gi://, để test bằng `node --test tests/unit`.
// `revealController.js` nối nó với timer GLib và tiến trình notch.
//
// - Bước 1 (Hidden -> Collapsed): giữ con trỏ trong dải giữa mép trên đủ `hoverRevealDelayMs`
//   (hoặc đẩy rào áp lực mép trên) để hiện dạng thu gọn, trừ khi layer ẩn hoặc còn cooldown.
// - Bước 2 (Collapsed -> Expanded): sau khi `NotchWindow` báo `hovered: true`, giữ đủ
//   `hoverExpandDelayMs` (khi `hoverExpand` bật, không có `expandBlocked` và không có `Short` OSD)
//   để gửi `open {reason: 'hover'}`. Thu gọn lại đặt `expandBlocked` cho tới khi rời chuột.
// - Activity `Long` (nhạc đang phát…) giữ nguyên ẩn mặc định và không giữ notch mở; chỉ `Short`
//   (OSD ngắn hạn) tự hiện và tạm giữ tới khi hết hạn.

export const TOP_HOVER_WIDTH = 290;

export const INITIAL_STATE = Object.freeze({
    revealed: false,
    reason: null,
    hovered: false,
    expanded: false,
    panelShown: false,
    visible: true,
    activity: false,
    activityKind: null,
    topHovering: false,
    expandBlocked: false,
    cooldownUntil: 0,
});

const START_HIDE = 'startHideTimer';
const CANCEL_HIDE = Object.freeze({type: 'cancelHideTimer'});
const CANCEL_REVEAL = Object.freeze({type: 'cancelRevealTimer'});
const CANCEL_EXPAND = Object.freeze({type: 'cancelExpandTimer'});

/**
 * Chuẩn hoá config để các caller/test cũ chỉ truyền `{hideDelayMs, cooldownMs}` vẫn hợp lệ.
 */
export function normalizeConfig(config) {
    return {
        hideDelayMs: config?.hideDelayMs ?? 1000,
        cooldownMs: config?.cooldownMs ?? 500,
        hoverExpand: config?.hoverExpand ?? true,
        hoverRevealDelayMs: config?.hoverRevealDelayMs ?? 250,
        hoverExpandDelayMs: config?.hoverExpandDelayMs ?? 500,
    };
}

export function isPointInRect(x, y, rect) {
    if (!rect || !Number.isFinite(x) || !Number.isFinite(y))
        return false;
    return x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h;
}

export function isInTopCenterStrip(x, y, monitor, panelHeight, width = TOP_HOVER_WIDTH) {
    if (!monitor || !Number.isFinite(x) || !Number.isFinite(y))
        return false;
    const height = Number.isFinite(panelHeight) ? Math.max(4, panelHeight) : 4;
    const x1 = monitor.x + Math.round((monitor.width - width) / 2);
    return y >= monitor.y && y < monitor.y + height && x >= x1 && x < x1 + width;
}

export function canStartExpand(state, config) {
    const cfg = normalizeConfig(config);
    return cfg.hoverExpand === true &&
        state.visible === true &&
        state.revealed === true &&
        state.expanded === false &&
        state.hovered === true &&
        !state.expandBlocked &&
        !state.activity;
}

/**
 * @param {object} state trạng thái hiện tại (bất biến)
 * @param {object} event `{type, ...}`: edge, topHover, topHoverTimeout, panel, hover, expanded,
 *   hideTimeout, expandTimeout, visible, activity, configChanged, clientRestarted
 * @param {object} config
 * @returns {{state: object, actions: object[]}}
 */
export function reduce(state, event, config) {
    const handler = HANDLERS[event?.type];
    return handler ? handler(state, event, config) : {state, actions: []};
}

const HANDLERS = {
    edge(state, {now}, config) {
        const cfg = normalizeConfig(config);
        if (!state.visible || state.revealed || now < state.cooldownUntil)
            return {state, actions: []};
        return revealed(state, 'edge', cfg);
    },

    topHover(state, {on, now}, config) {
        const cfg = normalizeConfig(config);
        if (!on) {
            if (!state.topHovering)
                return {state, actions: []};
            return {state: update(state, {topHovering: false}), actions: [CANCEL_REVEAL]};
        }
        if (state.topHovering === true)
            return {state, actions: []};
        const next = update(state, {topHovering: true});
        if (state.visible && !state.revealed && !state.panelShown && now >= state.cooldownUntil) {
            if (cfg.hoverRevealDelayMs <= 0)
                return revealed(next, 'hover', cfg);
            return {state: next, actions: [startReveal(cfg)]};
        }
        return {state: next, actions: []};
    },

    topHoverTimeout(state, {now}, config) {
        const cfg = normalizeConfig(config);
        if (!state.topHovering || !state.visible || state.revealed || state.panelShown || now < state.cooldownUntil)
            return {state, actions: []};
        return revealed(state, 'hover', cfg);
    },

    panel(state, {shown, now}, config) {
        const cfg = normalizeConfig(config);
        const next = update(state, {panelShown: shown});
        if (shown) {
            const cleared = update(next, {topHovering: false});
            if (cleared.revealed)
                return {state: cleared, actions: [CANCEL_REVEAL, timerAction(cleared, cfg)]};
            if (!cleared.visible)
                return {state: cleared, actions: [CANCEL_REVEAL]};
            return {
                state: update(cleared, {revealed: true, reason: 'panel', expandBlocked: false}),
                actions: [CANCEL_REVEAL, reveal(true, 'panel')],
            };
        }
        if (!next.revealed || next.hovered || next.expanded || next.activity)
            return {state: next, actions: []};
        return concealed(next, now + cfg.cooldownMs);
    },

    hover(state, {on}, config) {
        const cfg = normalizeConfig(config);
        if (on) {
            if (state.hovered)
                return {state, actions: []};
            const next = update(state, {hovered: true});
            const actions = [timerAction(next, cfg)];
            if (canStartExpand(next, cfg))
                actions.push(expandAction(cfg));
            return {state: next, actions};
        }
        if (!state.hovered && !state.expandBlocked)
            return {state, actions: []};
        const next = update(state, {hovered: false, expandBlocked: false});
        return {state: next, actions: [CANCEL_EXPAND, timerAction(next, cfg)]};
    },

    expanded(state, {on}, config) {
        const cfg = normalizeConfig(config);
        if (on) {
            const changes = {
                expanded: true,
                topHovering: false,
                expandBlocked: false,
            };
            if (!state.revealed && state.visible) {
                changes.revealed = true;
                changes.reason = state.reason ?? 'key';
            }
            return {
                state: update(state, changes),
                actions: [CANCEL_REVEAL, CANCEL_EXPAND, CANCEL_HIDE],
            };
        }
        const next = update(state, {
            expanded: false,
            expandBlocked: state.revealed && state.hovered,
        });
        return {state: next, actions: [CANCEL_EXPAND, timerAction(next, cfg)]};
    },

    hideTimeout(state, {now}, config) {
        const cfg = normalizeConfig(config);
        if (!state.revealed || !shouldHideLater(state))
            return {state, actions: []};
        return concealed(state, now + cfg.cooldownMs);
    },

    expandTimeout(state, _event, config) {
        const cfg = normalizeConfig(config);
        if (!canStartExpand(state, cfg))
            return {state, actions: []};
        return {state, actions: [{type: 'open', reason: 'hover'}]};
    },

    visible(state, {on}, config) {
        const cfg = normalizeConfig(config);
        if (!on) {
            const next = update(state, {visible: false, topHovering: false, expandBlocked: false});
            return next.revealed
                ? concealed(next, next.cooldownUntil)
                : {state: next, actions: [CANCEL_REVEAL, CANCEL_EXPAND]};
        }
        const next = update(state, {visible: true});
        if (next.revealed)
            return {state: next, actions: []};
        if (next.panelShown) {
            return {
                state: update(next, {revealed: true, reason: 'panel', topHovering: false, expandBlocked: false}),
                actions: [CANCEL_REVEAL, reveal(true, 'panel')],
            };
        }
        if (next.activity)
            return revealed(next, 'activity', cfg);
        return {state: next, actions: []};
    },

    activity(state, {on, kind}, config) {
        const cfg = normalizeConfig(config);
        const nextKind = on ? (kind === 'short' ? 'short' : 'long') : null;
        const next = update(state, {
            activity: nextKind === 'short',
            activityKind: nextKind,
        });
        if (nextKind === 'short') {
            if (next.revealed)
                return {state: next, actions: [CANCEL_HIDE, CANCEL_EXPAND]};
            if (!next.visible)
                return {state: next, actions: [CANCEL_EXPAND]};
            return revealed(next, 'activity', cfg);
        }
        if (!state.activity)
            return {state: next, actions: []};
        if (next.revealed && canStartExpand(next, cfg))
            return {state: next, actions: [CANCEL_HIDE, expandAction(cfg)]};
        if (next.revealed && shouldHideLater(next))
            return {state: next, actions: [CANCEL_EXPAND, startHide(cfg)]};
        return {state: next, actions: [CANCEL_EXPAND]};
    },

    configChanged(state, event, config) {
        const cfg = normalizeConfig(config);
        if (!cfg.hoverExpand)
            return {state, actions: [CANCEL_EXPAND]};
        if (event?.prevConfig !== undefined) {
            const prevCfg = normalizeConfig(event.prevConfig);
            if (prevCfg.hoverExpand === true && prevCfg.hoverExpandDelayMs === cfg.hoverExpandDelayMs)
                return {state, actions: []};
        }
        if (canStartExpand(state, cfg))
            return {state, actions: [expandAction(cfg)]};
        return {state, actions: []};
    },

    clientRestarted(state, _event, config) {
        const cfg = normalizeConfig(config);
        // Tiến trình mới chưa biết activity nào: nó báo lại sau `ready` (nền chung T3).
        const next = update(state, {
            hovered: false,
            expanded: false,
            activity: false,
            activityKind: null,
            expandBlocked: false,
            topHovering: false,
        });
        if (!next.revealed)
            return {state: next, actions: [CANCEL_REVEAL, CANCEL_EXPAND]};
        return revealed(update(next, {revealed: false}), next.reason, cfg);
    },
};

function update(state, changes) {
    return Object.freeze({...state, ...changes});
}

function reveal(on, reason) {
    return {type: 'reveal', on, reason};
}

// Đang ghép trong thanh hidetopbar thì thanh quyết định; có Short activity thì giữ: không đếm giờ.
function shouldHideLater(state) {
    return !state.hovered && !state.expanded && !state.panelShown && !state.activity;
}

function startHide(cfg) {
    return {type: START_HIDE, ms: cfg.hideDelayMs};
}

function startReveal(cfg) {
    return {type: 'startRevealTimer', ms: cfg.hoverRevealDelayMs};
}

function expandAction(cfg) {
    return cfg.hoverExpandDelayMs <= 0
        ? {type: 'open', reason: 'hover'}
        : {type: 'startExpandTimer', ms: cfg.hoverExpandDelayMs};
}

function timerAction(state, cfg) {
    return state.revealed && shouldHideLater(state) ? startHide(cfg) : CANCEL_HIDE;
}

function revealed(state, reason, cfg) {
    const next = update(state, {
        revealed: true,
        reason,
        topHovering: false,
        expandBlocked: false,
    });
    const actions = [CANCEL_REVEAL, CANCEL_EXPAND, reveal(true, reason)];
    if (shouldHideLater(next))
        actions.push(startHide(cfg));
    else if (canStartExpand(next, cfg))
        actions.push(expandAction(cfg));
    return {state: next, actions};
}

function concealed(state, cooldownUntil) {
    return {
        state: update(state, {
            revealed: false,
            topHovering: false,
            expandBlocked: false,
            cooldownUntil,
        }),
        actions: [CANCEL_REVEAL, CANCEL_EXPAND, CANCEL_HIDE, reveal(false, state.reason)],
    };
}
