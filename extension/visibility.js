// Layer notch chỉ hiện khi không có overview (quyết định 7) và màn hình chính không fullscreen.
// Khoá máy không cần theo dõi: metadata chỉ khai báo session-mode `user`, nên gnome-shell tắt cả
// extension khi khoá.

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
        // layoutManager nối 'in-fullscreen-changed' từ lúc khởi động nên đã cập nhật inFullscreen trước.
        this._connect(global.display, 'in-fullscreen-changed', () => this._sync());
        this._connect(Main.layoutManager, 'monitors-changed', () => this._sync());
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
        return !this._isOverviewOpen && !Main.layoutManager.primaryMonitor?.inFullscreen;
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
