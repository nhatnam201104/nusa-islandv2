// Ghép notch vào giữa top bar khi thanh hiện (spike S10, `panelDock.js`).
//
// - Thanh hiện quá nửa: client vẽ viên nang (tin `dock {w, h}`), extension dịch layer bằng translation cho
//   khớp chỗ giữ chỗ trong `_centerBox` và lề của `liquid-glass`. Translation là việc của compositor,
//   client không cần vẽ lại; Mutter tính transform của actor khi chuyển toạ độ con trỏ nên click vẫn trúng.
// - Thanh ẩn (hidetopbar kéo panelBox lên trên mép): `dock null`, notch dính mép trên.
// - Notch mở rộng: bỏ translation, panel mở rộng luôn bám mép trên ở giữa màn hình (sửa lỗi spike:
//   panel mở rộng bị lệch theo vị trí viên nang trên thanh).

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import St from 'gi://St';

import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const LIQUID_GLASS_UUID = 'liquid-glass@thinkingcoding1231.gmail.com';
const LIQUID_GLASS_KEYS = ['top-bar-style', 'top-bar-margin-top', 'top-bar-margin-bottom', 'top-bar-attach-to-edge'];

// Bề ngang viên nang khi ghép vào thanh (220 pt @ 1,25× = 275 px), và khoảng hở hai bên.
export const DOCKED_PILL_WIDTH = 275;
const SLOT_GAP = 10;
// Thanh lộ ra quá nửa thì chuyển sang ghép, để đổi hình dạng giữa lúc thanh đang trượt.
const DOCK_THRESHOLD = 0.5;
const SLIDE_RESET_MS = 420;
const ALLOC_RETRY_MS = 100;
const MAX_ALLOC_RETRIES = 25;

export class PanelDock {
    /**
     * @param {object} params
     * @param {Clutter.Actor} params.layer actor layer của notch, được dịch theo thanh
     * @param {(size: {w: number, h: number} | null) => void} params.onChange đổi chế độ hoặc kích thước
     * @param {object} params.log
     */
    constructor({layer, onChange, log}) {
        this._layer = layer;
        this._onChange = onChange;
        this._log = log;
        this._signals = [];
        this._glassSettings = null;
        this._glassSettingsIds = [];
        this._size = null;
        this._offset = {dx: 0, dy: 0};
        this._isExpanded = false;
        this._unifiedAutohide = false;
        this._isPanelRevealed = false;
        this._laterId = 0;
        this._allocRetryId = 0;
        this._allocRetries = 0;
        this._resetOffsetTimerId = 0;

        this._slot = new St.Widget({name: 'nusaNotchSlot', width: DOCKED_PILL_WIDTH + 2 * SLOT_GAP});
        Main.panel._centerBox.add_child(this._slot);

        const {uiGroup, panelBox} = Main.layoutManager;
        for (const prop of ['y', 'visible', 'height', 'translation-y'])
            this._connect(panelBox, `notify::${prop}`, () => this.sync());
        this._connect(Main.panel, 'notify::allocation', () => this.sync());
        if (Main.panel._centerBox)
            this._connect(Main.panel._centerBox, 'notify::allocation', () => this.sync());
        this._connect(this._slot, 'notify::allocation', () => this.sync());
        this._connect(this._slot, 'notify::mapped', () => this.sync());
        this._connect(Main.layoutManager, 'startup-complete', () => this.sync());
        this._connect(Main.layoutManager, 'monitors-changed', () => this.sync());
        if (uiGroup)
            this._connect(uiGroup, 'child-added', () => this.sync());
        this._connect(Main.extensionManager, 'extension-state-changed', (_m, ext) => {
            if (ext.uuid === LIQUID_GLASS_UUID)
                this._watchLiquidGlass();
        });
        this._watchLiquidGlass();
    }

    /** `{w, h}` của viên nang khi đang ghép, null khi dính mép trên. */
    get size() {
        return this._size;
    }

    /** Thanh đang lộ quá nửa (`revealed > DOCK_THRESHOLD`). */
    get isPanelRevealed() {
        return this._isPanelRevealed;
    }

    /** Khi bật cùng hidetopbar: trượt viên nang theo 1:1 ngay từ đầu/cuối hành trình thanh. */
    setUnifiedAutohide(enabled) {
        const next = Boolean(enabled);
        if (this._unifiedAutohide === next)
            return;
        this._unifiedAutohide = next;
        this.sync();
    }

    /** Vùng chữ nhật của viên nang khi ghép trên thanh, null nếu thanh ẩn hoặc chưa có allocation. */
    get hoverRect() {
        const {panelBox, primaryMonitor: monitor} = Main.layoutManager;
        if (!monitor || !panelBox.visible || !this._slot?.has_allocation())
            return null;
        const geometry = this._capsuleGeometry();
        if (!geometry)
            return null;
        return {
            x: monitor.x + Math.round((monitor.width - DOCKED_PILL_WIDTH) / 2) + geometry.dx,
            y: monitor.y + Math.max(0, geometry.dy),
            w: DOCKED_PILL_WIDTH,
            h: Math.round(geometry.height),
        };
    }

    /** Notch mở rộng thì panel bám mép trên, không dịch theo thanh. */
    setExpanded(isExpanded) {
        this._isExpanded = isExpanded;
        this._applyTranslation();
    }

    sync() {
        // Panel vừa hiện lại (sau fullscreen, sau hidetopbar) chưa có allocation, và notify::allocation
        // không bắn lại nếu box không đổi (bẫy 8 của spike): hẹn sync trước khung kế tiếp.
        if (Main.layoutManager.panelBox.visible && this._slot.mapped && !this._slot.has_allocation()) {
            this._syncBeforeRedraw();
            return;
        }
        this._cancelAllocRetry();
        const geometry = this._capsuleGeometry();
        const prevSize = this._size;
        const prevRevealed = this._isPanelRevealed;
        const isDocked = geometry !== null && (this._unifiedAutohide ? geometry.revealed > 0.02 : geometry.revealed > DOCK_THRESHOLD);
        const isPanelRevealed = this._unifiedAutohide ? isDocked : (geometry !== null && geometry.revealed > DOCK_THRESHOLD);
        const size = isDocked ? {w: DOCKED_PILL_WIDTH, h: Math.round(geometry.height)} : null;
        const changed = size?.w !== prevSize?.w || size?.h !== prevSize?.h || isPanelRevealed !== prevRevealed;
        this._size = size;
        this._isPanelRevealed = isPanelRevealed;
        if (isDocked) {
            this._cancelResetOffsetTimer();
            this._offset = {
                dx: geometry.dx,
                dy: this._unifiedAutohide ? geometry.dy : Math.max(0, geometry.dy),
            };
        } else if (this._unifiedAutohide && prevSize !== null) {
            // Thanh vừa ẩn khỏi màn hình: giữ layer ngoài mép trên trong lúc client hoàn tất thu về 0
            // rồi mới trả translation về 0, tránh khung cuối thoáng hiện ở y = 0.
            const offscreenDy = Math.min(this._offset.dy, -(Main.panel?.height || 38));
            this._offset = {dx: 0, dy: offscreenDy};
            this._scheduleResetOffset();
        } else {
            this._cancelResetOffsetTimer();
            this._offset = {dx: 0, dy: 0};
        }
        this._applyTranslation();
        if (changed)
            this._onChange(size);
    }

    destroy() {
        this._cancelResetOffsetTimer();
        this._cancelAllocRetry();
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

    _scheduleResetOffset() {
        this._cancelResetOffsetTimer();
        this._resetOffsetTimerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SLIDE_RESET_MS, () => {
            this._resetOffsetTimerId = 0;
            if (this._size === null) {
                this._offset = {dx: 0, dy: 0};
                this._applyTranslation();
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _cancelResetOffsetTimer() {
        if (this._resetOffsetTimerId)
            GLib.source_remove(this._resetOffsetTimerId);
        this._resetOffsetTimerId = 0;
    }

    _applyTranslation() {
        const {dx, dy} = this._isExpanded ? {dx: 0, dy: 0} : this._offset;
        this._layer.translation_x = dx;
        this._layer.translation_y = dy;
    }

    _syncBeforeRedraw() {
        if (this._laterId)
            return;
        this._laterId = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._laterId = 0;
            // BEFORE_REDRAW chạy trước bước layout của khung này. get_allocation_box() ép stage layout
            // ngay để đọc được vị trí chỗ giữ chỗ, không phải chờ thêm một khung.
            this._slot?.get_allocation_box();
            if (this._slot?.has_allocation()) {
                this._cancelAllocRetry();
                this.sync();
            } else {
                this._scheduleAllocRetry();
            }
            return false;
        });
    }

    _scheduleAllocRetry() {
        if (this._allocRetryId)
            return;
        this._allocRetries = 0;
        this._allocRetryId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ALLOC_RETRY_MS, () => {
            if (!Main.layoutManager.panelBox.visible || !this._slot?.mapped) {
                this._allocRetryId = 0;
                return GLib.SOURCE_REMOVE;
            }
            this._slot.get_allocation_box();
            if (this._slot.has_allocation()) {
                this._allocRetryId = 0;
                this.sync();
                return GLib.SOURCE_REMOVE;
            }
            this._allocRetries++;
            if (this._allocRetries >= MAX_ALLOC_RETRIES) {
                this._allocRetryId = 0;
                this._log.warn('dock: slot still has no allocation, keeping current mode');
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    }

    _cancelAllocRetry() {
        if (this._allocRetryId)
            GLib.source_remove(this._allocRetryId);
        this._allocRetryId = 0;
        this._allocRetries = 0;
    }

    // Vị trí viên nang so với chỗ notch đứng khi dính mép (giữa mép trên màn hình chính).
    // null nếu thanh không hiện hoặc chưa có allocation.
    _capsuleGeometry() {
        const {uiGroup, panelBox, primaryMonitor: monitor} = Main.layoutManager;
        if (!monitor || !panelBox.visible || (uiGroup && !uiGroup.contains(panelBox)) || !this._slot.has_allocation())
            return null;
        const panelHeight = Main.panel.height;
        if (panelHeight < 1)
            return null;

        // Đọc toạ độ cục bộ trong `uiGroup`: lúc mở máy `uiGroup` scale từ 0,75 → 1, nếu dùng
        // get_transformed_position() sẽ bị nhiễm scale đó trong khi layer notch nằm ngay trong `uiGroup`.
        const panelY = panelBox.y + (panelBox.translation_y ?? 0);
        const revealed = (panelY - monitor.y + panelHeight) / panelHeight;
        const {top, bottom} = this._capsuleInsets();
        const slotX = uiGroup?.contains?.(this._slot)
            ? xRelativeToAncestor(this._slot, uiGroup)
            : this._slot.get_transformed_position()[0];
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

    _watchLiquidGlass() {
        this._unwatchLiquidGlass();
        const ext = Main.extensionManager.lookup(LIQUID_GLASS_UUID);
        if (ext?.state === ExtensionState.ACTIVE) {
            try {
                this._glassSettings = loadExtensionSettings(ext);
                this._glassSettingsIds = LIQUID_GLASS_KEYS.map(key =>
                    this._glassSettings.connect(`changed::${key}`, () => this.sync()));
            } catch (e) {
                this._log.warn(`liquid-glass settings unavailable, docking without margins: ${e.message}`);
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

function xRelativeToAncestor(actor, ancestor) {
    let x = 0;
    for (let cur = actor; cur && cur !== ancestor; cur = cur.get_parent())
        x += cur.x + (cur.translation_x ?? 0);
    return x;
}
