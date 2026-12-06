// Layer notch chỉ hiện khi không có overview (quyết định 7), màn hình chính không fullscreen,
// và không khoá máy. Từ Mốc 5 (`session-modes` có `unlock-dialog`), extension vẫn sống khi khoá
// máy nên phải ẩn layer GTK4 (không lộ Home/Clipboard đè lên screenShieldGroup) và gửi `visible: false`.

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class Visibility {
    /** @param {{onChange: (visible: boolean) => void}} params */
    constructor({onChange}) {
        this._onChange = onChange;
        this._signals = [];
        // 'showing' bắn lúc bắt đầu mở, 'hidden' lúc đóng xong: ẩn notch suốt quá trình animation.
        this._isOverviewOpen = Main.overview.visible;
        this._visible = this._compute();

        this._connect(Main.overview, 'showing', () => this._setOverview(true));
        this._connect(Main.overview, 'hidden', () => this._setOverview(false));
        this._connect(Main.layoutManager, 'startup-complete', () => this._sync());
        // layoutManager nối 'in-fullscreen-changed' từ lúc khởi động nên đã cập nhật inFullscreen trước.
        this._connect(global.display, 'in-fullscreen-changed', () => this._sync());
        this._connect(Main.layoutManager, 'monitors-changed', () => this._sync());
        this._connect(Main.sessionMode, 'updated', () => this._sync());
        if (Main.screenShield)
            this._connect(Main.screenShield, 'active-changed', () => this._sync());
    }

    get visible() {
        return this._visible;
    }

    destroy() {
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
    }

    _setOverview(isOpen) {
        this._isOverviewOpen = isOpen;
        this._sync();
    }

    _compute() {
        return !this._isOverviewOpen &&
            !Main.layoutManager._startingUp &&
            !Main.layoutManager.primaryMonitor?.inFullscreen &&
            !Main.sessionMode?.isLocked &&
            !Main.screenShield?.locked;
    }

    _sync() {
        const visible = this._compute();
        if (visible === this._visible)
            return;
        this._visible = visible;
        this._onChange(visible);
    }

    _connect(obj, signal, handler) {
        this._signals.push([obj, obj.connect(signal, handler)]);
    }
}
