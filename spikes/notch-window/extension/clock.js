// Dời đồng hồ (dateMenu) từ giữa top bar sang cuối khu bên phải, trả về chỗ cũ khi tắt.

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class ClockMover {
    constructor(log) {
        this._log = log;
        this._originalIndex = -1;
    }

    move() {
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || container.get_parent() !== center) {
            this._log('clock not in center box, leaving it alone');
            return;
        }
        this._originalIndex = center.get_children().indexOf(container);
        center.remove_child(container);
        right.add_child(container);
    }

    restore() {
        const container = Main.panel.statusArea.dateMenu?.container;
        const {_centerBox: center, _rightBox: right} = Main.panel;
        if (!container || container.get_parent() !== right || this._originalIndex < 0)
            return;
        right.remove_child(container);
        center.insert_child_at_index(container, this._originalIndex);
        this._originalIndex = -1;
    }
}
