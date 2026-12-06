// Chạy `revealPolicy` với timer GLib thật và gửi tin `reveal` / `open` cho tiến trình notch.
// Timer ẩn / mở rộng chỉ tồn tại khi cần: nhàn rỗi thì không có timer nào (quyết định 10).

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {INITIAL_STATE, normalizeConfig, reduce} from './revealPolicy.js';

const nowMs = () => GLib.get_monotonic_time() / 1000;
const BUTTON_MASK = Clutter.ModifierType.BUTTON1_MASK |
    Clutter.ModifierType.BUTTON2_MASK |
    Clutter.ModifierType.BUTTON3_MASK;

function canHoverInteract() {
    if (Main?.actionMode !== undefined &&
        Shell?.ActionMode?.NORMAL !== undefined &&
        Main.actionMode !== Shell.ActionMode.NORMAL)
        return false;
    if (typeof global !== 'undefined' && typeof global.get_pointer === 'function') {
        const [, , mods] = global.get_pointer();
        if ((mods & BUTTON_MASK) !== 0)
            return false;
    }
    return true;
}

export class RevealController {
    /**
     * @param {object} params
     * @param {object} params.config
     * @param {(msg: object) => void} params.send
     * @param {boolean} params.visible layer có đang hiện lúc khởi tạo
     * @param {((state: object) => void)|null} [params.onStateChange]
     */
    constructor({config, send, visible, onStateChange = null}) {
        this._config = normalizeConfig(config);
        this._send = send;
        this._onStateChange = onStateChange;
        this._state = Object.freeze({...INITIAL_STATE, visible});
        this._hideTimerId = 0;
        this._revealTimerId = 0;
        this._expandTimerId = 0;
    }

    get state() {
        return this._state;
    }

    edge() {
        this._dispatch({type: 'edge', now: nowMs()});
    }

    topHover(on) {
        this._dispatch({type: 'topHover', on: on === true, now: nowMs()});
    }

    panel(shown) {
        this._dispatch({type: 'panel', shown, now: nowMs()});
    }

    hover(on) {
        this._dispatch({type: 'hover', on});
    }

    expanded(on) {
        this._dispatch({type: 'expanded', on});
    }

    visible(on) {
        this._dispatch({type: 'visible', on});
    }

    /** Tiến trình báo có/không có activity (tin `activity`). */
    activity(on, kind = null) {
        this._dispatch({type: 'activity', on, kind});
    }

    updateConfig(partial) {
        const prevConfig = this._config;
        this._config = normalizeConfig({...this._config, ...partial});
        this._dispatch({type: 'configChanged', prevConfig});
    }

    clientRestarted() {
        this._dispatch({type: 'clientRestarted'});
    }

    destroy() {
        this._cancelHideTimer();
        this._cancelRevealTimer();
        this._cancelExpandTimer();
    }

    _dispatch(event) {
        const prevState = this._state;
        const {state, actions} = reduce(prevState, event, this._config);
        this._state = state;
        actions.forEach(action => this._apply(action));
        if (state !== prevState)
            this._onStateChange?.(this._state);
    }

    _apply(action) {
        switch (action.type) {
        case 'reveal':
            this._send({t: 'reveal', on: action.on, reason: action.reason});
            break;
        case 'open':
            this._cancelExpandTimer();
            if (action.reason === 'hover' && !canHoverInteract())
                break;
            this._send({t: 'open', reason: action.reason});
            break;
        case 'startHideTimer':
            this._cancelHideTimer();
            this._hideTimerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, Math.max(0, Math.round(action.ms)), () => {
                this._hideTimerId = 0;
                this._dispatch({type: 'hideTimeout', now: nowMs()});
                return GLib.SOURCE_REMOVE;
            });
            break;
        case 'cancelHideTimer':
            this._cancelHideTimer();
            break;
        case 'startRevealTimer':
            this._cancelRevealTimer();
            this._revealTimerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, Math.max(0, Math.round(action.ms)), () => {
                this._revealTimerId = 0;
                if (!canHoverInteract()) {
                    this._dispatch({type: 'topHover', on: false, now: nowMs()});
                    return GLib.SOURCE_REMOVE;
                }
                this._dispatch({type: 'topHoverTimeout', now: nowMs()});
                return GLib.SOURCE_REMOVE;
            });
            break;
        case 'cancelRevealTimer':
            this._cancelRevealTimer();
            break;
        case 'startExpandTimer':
            this._cancelExpandTimer();
            this._expandTimerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, Math.max(0, Math.round(action.ms)), () => {
                this._expandTimerId = 0;
                if (!canHoverInteract())
                    return GLib.SOURCE_REMOVE;
                this._dispatch({type: 'expandTimeout', now: nowMs()});
                return GLib.SOURCE_REMOVE;
            });
            break;
        case 'cancelExpandTimer':
            this._cancelExpandTimer();
            break;
        default:
            throw new Error(`unknown reveal action ${action.type}`);
        }
    }

    _cancelHideTimer() {
        if (this._hideTimerId)
            GLib.source_remove(this._hideTimerId);
        this._hideTimerId = 0;
    }

    _cancelRevealTimer() {
        if (this._revealTimerId)
            GLib.source_remove(this._revealTimerId);
        this._revealTimerId = 0;
    }

    _cancelExpandTimer() {
        if (this._expandTimerId)
            GLib.source_remove(this._expandTimerId);
        this._expandTimerId = 0;
    }
}
