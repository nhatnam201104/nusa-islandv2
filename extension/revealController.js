// Chạy `revealPolicy` với timer GLib thật và gửi tin `reveal` cho tiến trình notch.
// Timer ẩn chỉ tồn tại khi notch đang hiện: nhàn rỗi thì không có timer nào (quyết định 10).

import GLib from 'gi://GLib';

import {INITIAL_STATE, reduce} from './revealPolicy.js';

const nowMs = () => GLib.get_monotonic_time() / 1000;

export class RevealController {
    /**
     * @param {object} params
     * @param {{hideDelayMs: number, cooldownMs: number}} params.config
     * @param {(msg: object) => void} params.send
     * @param {boolean} params.visible layer có đang hiện lúc khởi tạo
     */
    constructor({config, send, visible}) {
        this._config = config;
        this._send = send;
        this._state = Object.freeze({...INITIAL_STATE, visible});
        this._hideTimerId = 0;
    }

    get state() {
        return this._state;
    }

    edge() {
        this._dispatch({type: 'edge', now: nowMs()});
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
    activity(on) {
        this._dispatch({type: 'activity', on});
    }

    clientRestarted() {
        this._dispatch({type: 'clientRestarted'});
    }

    destroy() {
        this._cancelHideTimer();
    }

    _dispatch(event) {
        const {state, actions} = reduce(this._state, event, this._config);
        this._state = state;
        actions.forEach(action => this._apply(action));
    }

    _apply(action) {
        switch (action.type) {
        case 'reveal':
            this._send({t: 'reveal', on: action.on, reason: action.reason});
            break;
        case 'startHideTimer':
            this._cancelHideTimer();
            this._hideTimerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, action.ms, () => {
                this._hideTimerId = 0;
                this._dispatch({type: 'hideTimeout', now: nowMs()});
                return GLib.SOURCE_REMOVE;
            });
            break;
        case 'cancelHideTimer':
            this._cancelHideTimer();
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
}
