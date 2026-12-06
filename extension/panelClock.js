// Dời đồng hồ (dateMenu) từ giữa top bar sang cuối khu bên phải để chừa chỗ cho notch (quyết định 3),
// trả về đúng vị trí cũ khi tắt.

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class PanelClock {
    constructor({log}) {
        this._log = log;
        this._originalIndex = -1;
        this._warnedNotInCenter = false;
        this._sessionUpdatedId = Main.sessionMode.connect('updated', () => this._sync());
        this._sync();
    }

    _sync() {
        if (Main.sessionMode?.isLocked)
            return;
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || container.get_parent() === right)
            return;
        if (container.get_parent() !== center) {
            if (this._originalIndex < 0 && !this._warnedNotInCenter) {
                this._warnedNotInCenter = true;
                this._log.warn('clock is not in the center box, leaving it alone');
            }
            return;
        }
        if (this._originalIndex < 0)
            this._originalIndex = center.get_children().indexOf(container);
        center.remove_child(container);
        right.add_child(container);
    }

    destroy() {
        if (this._sessionUpdatedId) {
            Main.sessionMode.disconnect(this._sessionUpdatedId);
            this._sessionUpdatedId = 0;
        }
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || this._originalIndex < 0 || container.get_parent() !== right)
            return;
        right.remove_child(container);
        center.insert_child_at_index(container, Math.min(this._originalIndex, center.get_n_children()));
        this._originalIndex = -1;
    }
}
