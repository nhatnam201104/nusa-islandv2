// Ghép notch vào giữa top bar khi thanh hiện ra (hướng 1).
//
// - Thanh ẩn (hidetopbar kéo panelBox lên trên mép màn hình): notch ở chế độ "edge", dính sát mép trên.
// - Thanh hiện: notch chuyển sang chế độ "docked", đổi thành viên nang cao đúng bằng viên nang kính của
//   liquid-glass (hoặc bằng chiều cao panel nếu không có liquid-glass) và nằm đúng chỗ giữ chỗ ở giữa thanh.
//
// Chỉ dịch layer bằng translation (phía compositor, không cần client vẽ lại). Mutter chuyển toạ độ con trỏ
// sang toạ độ surface qua transform của actor, nên click vẫn trúng notch sau khi dịch.

import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';

import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const LIQUID_GLASS_UUID = 'liquid-glass@thinkingcoding1231.gmail.com';
const LIQUID_GLASS_KEYS = ['top-bar-style', 'top-bar-margin-top', 'top-bar-margin-bottom', 'top-bar-attach-to-edge'];

// Bề ngang viên notch khi ghép vào thanh, và khoảng hở hai bên trong chỗ giữ chỗ.
export const DOCKED_PILL_WIDTH = 220;
const SLOT_GAP = 8;
// Thanh lộ ra quá nửa thì chuyển sang docked, để đổi hình dạng giữa lúc thanh đang trượt.
const DOCK_THRESHOLD = 0.5;

export const DockMode = Object.freeze({EDGE: 'edge', DOCKED: 'docked'});

export class PanelDock {
    // onModeChange(mode, {width, height}) được gọi khi đổi chế độ hoặc khi kích thước viên nang đổi.
    constructor({layer, onModeChange, log}) {
        this._layer = layer;
        this._onModeChange = onModeChange;
        this._log = log;
        this._signals = [];
        this._glassSettings = null;
        this._glassSettingsIds = [];
        this._mode = DockMode.EDGE;
        this._size = null;
        this._laterId = 0;

        this._slot = new St.Widget({name: 'nusaNotchSlot', width: DOCKED_PILL_WIDTH + 2 * SLOT_GAP});
        Main.panel._centerBox.add_child(this._slot);

        const {panelBox} = Main.layoutManager;
        for (const prop of ['y', 'visible', 'height'])
            this._connect(panelBox, `notify::${prop}`, () => this.sync());
        this._connect(Main.panel, 'notify::allocation', () => this.sync());
        this._connect(this._slot, 'notify::allocation', () => this.sync());
        this._connect(Main.extensionManager, 'extension-state-changed', (_m, ext) => {
            if (ext.uuid === LIQUID_GLASS_UUID)
                this._watchLiquidGlass();
        });
        this._watchLiquidGlass();
    }

    get mode() {
        return this._mode;
    }

    // {width, height} của viên nang khi docked, null khi edge.
    get size() {
        return this._size;
    }

    // Client vừa (re)spawn: gửi lại chế độ hiện tại.
    resend() {
        this._notify();
    }

    sync() {
        // Panel vừa hiện lại (sau fullscreen, sau hidetopbar) chưa có allocation. notify::allocation của chỗ
        // giữ chỗ không bắn lại nếu box không đổi, nên tự hẹn sync ở lượt trước khi vẽ khung kế tiếp.
        if (Main.layoutManager.panelBox.visible && !this._slot.has_allocation()) {
            this._syncBeforeRedraw();
            return;
        }
        const geometry = this._capsuleGeometry();
        const isDocked = geometry !== null && geometry.revealed > DOCK_THRESHOLD;
        const mode = isDocked ? DockMode.DOCKED : DockMode.EDGE;
        const size = isDocked ? {width: DOCKED_PILL_WIDTH, height: geometry.height} : null;
        const changed = mode !== this._mode || size?.height !== this._size?.height;
        this._mode = mode;
        this._size = size;

        this._layer.translation_x = isDocked ? geometry.dx : 0;
        this._layer.translation_y = isDocked ? Math.max(0, geometry.dy) : 0;
        if (changed)
            this._notify();
    }

    destroy() {
        if (this._laterId)
            global.compositor.get_laters().remove(this._laterId);
        this._laterId = 0;
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this._unwatchLiquidGlass();
        this._layer.translation_x = 0;
        this._layer.translation_y = 0;
        this._slot.destroy();
        this._slot = null;
    }

    _syncBeforeRedraw() {
        if (this._laterId)
            return;
        this._laterId = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._laterId = 0;
            // BEFORE_REDRAW chạy trước bước layout của khung này. get_allocation_box() ép stage layout ngay
            // để đọc được vị trí chỗ giữ chỗ, không phải chờ thêm một khung.
            this._slot?.get_allocation_box();
            if (this._slot?.has_allocation())
                this.sync();
            else
                this._log('dock: slot still has no allocation, staying in current mode');
            return false;
        });
    }

    // ---------- hình học ----------

    // Vị trí viên nang so với chỗ notch đứng khi ở chế độ edge (giữa mép trên màn hình chính).
    // null nếu thanh không hiện hoặc chưa có allocation.
    _capsuleGeometry() {
        const {panelBox, primaryMonitor: monitor} = Main.layoutManager;
        if (!monitor || !panelBox.visible || !this._slot.has_allocation())
            return null;
        const panelHeight = Main.panel.height;
        if (panelHeight < 1)
            return null;

        const [, panelY] = panelBox.get_transformed_position();
        const revealed = (panelY - monitor.y + panelHeight) / panelHeight;
        const {top, bottom} = this._capsuleInsets();
        const [slotX] = this._slot.get_transformed_position();
        const slotCenter = slotX + this._slot.width / 2;
        return {
            revealed,
            dx: Math.round(slotCenter - (monitor.x + monitor.width / 2)),
            dy: Math.round(panelY - monitor.y + top),
            height: panelHeight - top - bottom,
        };
    }

    // Lề trên/dưới của viên nang kính, khớp với cách liquid-glass tính (topBarManager._sync).
    _capsuleInsets() {
        const settings = this._glassSettings;
        if (!settings || settings.get_string('top-bar-style') === 'off')
            return {top: 0, bottom: 0};
        const top = settings.get_boolean('top-bar-attach-to-edge') ? 0 : settings.get_int('top-bar-margin-top');
        return {top, bottom: settings.get_int('top-bar-margin-bottom')};
    }

    // ---------- liquid-glass ----------

    _watchLiquidGlass() {
        this._unwatchLiquidGlass();
        const ext = Main.extensionManager.lookup(LIQUID_GLASS_UUID);
        if (ext?.state === ExtensionState.ACTIVE) {
            try {
                this._glassSettings = loadExtensionSettings(ext);
                this._glassSettingsIds = LIQUID_GLASS_KEYS.map(key =>
                    this._glassSettings.connect(`changed::${key}`, () => this.sync()));
            } catch (e) {
                this._log(`liquid-glass settings unavailable, docking without margins: ${e.message}`);
                this._glassSettings = null;
            }
        }
        this.sync();
    }

    _unwatchLiquidGlass() {
        this._glassSettingsIds.forEach(id => this._glassSettings.disconnect(id));
        this._glassSettingsIds = [];
        this._glassSettings = null;
    }

    _notify() {
        this._onModeChange(this._mode, this._size);
    }

    _connect(obj, signal, handler) {
        this._signals.push([obj, obj.connect(signal, handler)]);
    }
}

// Đọc GSettings của extension khác theo schema đóng gói trong thư mục của nó.
function loadExtensionSettings(ext) {
    const id = ext.metadata['settings-schema'] ?? `org.gnome.shell.extensions.${ext.uuid}`;
    const dir = ext.dir.get_child('schemas');
    const source = Gio.SettingsSchemaSource.new_from_directory(
        dir.get_path(), Gio.SettingsSchemaSource.get_default(), false);
    const schema = source.lookup(id, true);
    if (!schema)
        throw new Error(`schema ${id} not found in ${dir.get_path()}`);
    for (const key of LIQUID_GLASS_KEYS) {
        if (!schema.has_key(key))
            throw new Error(`schema ${id} has no key ${key}`);
    }
    return new Gio.Settings({settings_schema: schema});
}
