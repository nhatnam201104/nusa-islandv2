// Dời đồng hồ (dateMenu) từ giữa top bar sang cuối khu bên phải để chừa chỗ cho notch (quyết định 3),
// trả về đúng vị trí cũ khi tắt.

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class PanelClock {
    constructor({log}) {
        this._log = log;
        this._originalIndex = -1;
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || container.get_parent() !== center) {
            this._log.warn('clock is not in the center box, leaving it alone');
            return;
        }
        this._originalIndex = center.get_children().indexOf(container);
        center.remove_child(container);
        right.add_child(container);
    }

    destroy() {
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || this._originalIndex < 0 || container.get_parent() !== right)
            return;
        right.remove_child(container);
        center.insert_child_at_index(container, Math.min(this._originalIndex, center.get_n_children()));
        this._originalIndex = -1;
    }
}
