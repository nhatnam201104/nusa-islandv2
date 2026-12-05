// Rào áp lực ở đoạn giữa mép trên màn hình chính, rộng bằng notch thu gọn (quyết định 10a).
// Chỉ dùng khi không có hidetopbar: có nó thì rào của nó gọi thanh xuống và notch ghép vào thanh.

import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Layout from 'resource:///org/gnome/shell/ui/layout.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const BUTTON_MASK = Clutter.ModifierType.BUTTON1_MASK | Clutter.ModifierType.BUTTON2_MASK |
    Clutter.ModifierType.BUTTON3_MASK;

// Đang kéo cửa sổ lên mép (phóng to, xếp ô) hoặc đang giữ nút chuột: không tính (quyết định 10b).
// Không dùng `event.grabbed`: Mutter 18 (backend native) đặt nó `true` cho mọi hit, kể cả khi không
// giữ nút nào (đo trong headless), nên lọc theo nó sẽ chặn hết.
function isDragging(_event) {
    const [, , mods] = global.get_pointer();
    return (mods & BUTTON_MASK) !== 0;
}

export class EdgeBarrier {
    /**
     * @param {object} params
     * @param {number} params.width bề ngang đoạn rào (px)
     * @param {number} params.threshold áp lực cần (px)
     * @param {number} params.timeoutMs cửa sổ cộng dồn áp lực
     * @param {() => void} params.onTrigger
     */
    constructor({width, threshold, timeoutMs, onTrigger}) {
        this._width = width;
        this._barrier = null;
        // ActionMode.NORMAL: không kích hoạt trong overview, lock screen, khi có modal.
        this._pressure = new Layout.PressureBarrier(threshold, timeoutMs, Shell.ActionMode.NORMAL);
        this._pressure.setEventFilter(isDragging);
        this._triggerId = this._pressure.connect('trigger', () => onTrigger());
        this._monitorsId = Main.layoutManager.connect('monitors-changed', () => this._build());
        this._build();
    }

    destroy() {
        Main.layoutManager.disconnect(this._monitorsId);
        this._pressure.disconnect(this._triggerId);
        this._removeBarrier();
        this._pressure.destroy();
    }

    _build() {
        this._removeBarrier();
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        const x1 = monitor.x + Math.round((monitor.width - this._width) / 2);
        this._barrier = new Meta.Barrier({
            backend: global.backend,
            x1, x2: x1 + this._width,
            y1: monitor.y, y2: monitor.y,
            directions: Meta.BarrierDirection.POSITIVE_Y,
        });
        this._pressure.addBarrier(this._barrier);
    }

    _removeBarrier() {
        if (!this._barrier)
            return;
        this._pressure.removeBarrier(this._barrier);
        this._barrier.destroy();
        this._barrier = null;
    }
}
