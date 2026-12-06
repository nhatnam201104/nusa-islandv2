// Layer riêng nằm ngay trên panelBox trong uiGroup, chứa window actor của notch (S10).
//
// Vì sao layer riêng: Mutter hạ mọi window actor xuống đáy *actor cha của nó* mỗi lần restack.
// `make_above` không đủ vì panel nằm trên cả window_group. Window actor nằm trong `_holder` chỉ chứa
// nó, nên việc hạ đó vô hại. Lớp nằm dưới notch (kính, T6) là con của layer, đặt dưới `_holder`:
// đi theo translation (ghép thanh) và visible (overview/fullscreen) của layer mà không cần đồng bộ.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export const LAYER_NAME = 'nusaNotchLayer';
const TEARDOWN_FALLBACK_MS = 2000;

export class NotchLayer {
    constructor({log}) {
        this._log = log;
        this._signals = [];
        this._sources = new Set();
        this._window = null;
        this._windowSizeId = 0;
        // [actor, id] của handler 'first-frame' đang chờ. Gỡ ngay khi tiến trình chết, vì actor
        // sẽ bị Mutter destroy và disconnect sau đó trên actor đã huỷ là lỗi.
        this._frameWatch = null;
        this._isDestroyed = false;

        this.actor = new Clutter.Actor({name: LAYER_NAME});
        this._holder = new Clutter.Actor({name: 'nusaNotchWindow'});
        this.actor.add_child(this._holder);
        const {uiGroup, panelBox} = Main.layoutManager;
        uiGroup.insert_child_above(this.actor, panelBox);
        this._keepAbovePanel();
        this._connect(Main.layoutManager, 'monitors-changed', () => this._placeOnPrimary());
        this._connect(Main.layoutManager, 'startup-complete', () => this._placeOnPrimary());
    }

    get window() {
        return this._window;
    }

    /**
     * Nhận cửa sổ notch vào layer. Gọi ngay trong `window-created`, lúc actor chưa map:
     * remove_child một window actor đang map gây GLib-CRITICAL (bẫy 1 của spike).
     */
    adopt(win, client) {
        const actor = win.get_compositor_private();
        if (!actor) {
            this._log.warn('no actor at window-created, notch stays below the top bar');
            return;
        }
        if (actor.mapped)
            this._log.warn('adopting a mapped window actor (expect GLib-CRITICAL)');
        this._unwatchWindowSize();
        actor.get_parent()?.remove_child(actor);
        this._holder.add_child(actor);
        this._window = win;
        this._whenFirstFrame(actor, () => this._pin(win, client));
    }

    /** Đặt `actor` ngay dưới cửa sổ notch (vd. lớp kính). */
    addUnderlay(actor) {
        this.actor.insert_child_below(actor, this._holder);
    }

    /** Ẩn cả layer khi overview/fullscreen. Ẩn là unmap actor, an toàn với mọi bẫy của spike. */
    setShown(isShown) {
        if (!this._isDestroyed)
            this.actor.visible = isShown;
    }

    /** Tiến trình đã chết: Mutter sẽ tự gỡ và destroy actor. */
    forget() {
        this._stopFrameWatch();
        this._unwatchWindowSize();
        this._window = null;
    }

    /**
     * Tắt an toàn: ẩn layer (unmap actor) ngay, rồi chờ Mutter gỡ actor sau khi tiến trình bị kill,
     * và chỉ destroy layer khi đã rỗng, ở lượt idle sau (bẫy 2: destroy trong signal `destroy` của
     * window actor làm gnome-shell abort). Bên gọi kill tiến trình ngay sau hàm này.
     */
    destroy() {
        if (this._isDestroyed)
            return;
        this._isDestroyed = true;
        this._stopFrameWatch();
        this._unwatchWindowSize();
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this._sources.forEach(id => GLib.source_remove(id));
        this._sources.clear();
        this.actor.hide();
        const windowActor = this._window?.get_compositor_private();
        this._window = null;
        teardownLayer(this.actor, this._holder, windowActor, this._log);
    }

    _pin(win, client) {
        if (this._isDestroyed || win !== this._window)
            return;
        win.set_type?.(Meta.WindowType.NOTIFICATION);
        if (win.override_constraints && Meta.WindowConstraint?.NONE !== undefined) {
            const none = Meta.WindowConstraint.NONE;
            win.override_constraints(none, none, none, none);
        }
        // Overview và Alt-Tab lọc theo skip_taskbar; NOTIFICATION ra khỏi tab list của Mutter.
        if (win.hide_from_window_list)
            win.hide_from_window_list();
        else
            client.hide_from_window_list(win);
        win.stick();
        win.make_above();
        this._placeOnPrimary();
        this._unwatchWindowSize();
        this._windowSizeId = win.connect('size-changed', () => this._placeOnPrimary());
        this._log.info('notch window pinned');
    }

    _placeOnPrimary() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!this._window || !monitor)
            return;
        const rect = this._window.get_frame_rect();
        const x = monitor.x + Math.round((monitor.width - rect.width) / 2);
        this._window.move_frame(true, x, monitor.y);
    }

    // hidetopbar gắn lại panelBox bằng removeChrome + addChrome, đưa nó lên đỉnh uiGroup (bẫy 6).
    // set_child_above_sibling chỉ đổi thứ tự, không gỡ actor đang map, nên an toàn.
    _keepAbovePanel() {
        const {uiGroup, panelBox} = Main.layoutManager;
        const raise = () => {
            const children = uiGroup.get_children();
            if (children.includes(panelBox) && children.indexOf(this.actor) < children.indexOf(panelBox))
                uiGroup.set_child_above_sibling(this.actor, panelBox);
        };
        this._connect(uiGroup, 'child-added', raise);
        raise();
    }

    // Không sửa cây actor ngay trong 'first-frame' (Mutter đang duyệt dở dữ liệu nội bộ): hoãn sang idle.
    _whenFirstFrame(actor, callback) {
        this._stopFrameWatch();
        const frameId = actor.connect('first-frame', () => {
            this._stopFrameWatch();
            const idleId = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
                this._sources.delete(idleId);
                callback();
                return GLib.SOURCE_REMOVE;
            });
            this._sources.add(idleId);
        });
        this._frameWatch = [actor, frameId];
    }

    _stopFrameWatch() {
        if (!this._frameWatch)
            return;
        const [actor, id] = this._frameWatch;
        this._frameWatch = null;
        actor.disconnect(id);
    }

    _unwatchWindowSize() {
        if (this._windowSizeId && this._window)
            this._window.disconnect(this._windowSizeId);
        this._windowSizeId = 0;
    }

    _connect(obj, signal, handler) {
        this._signals.push([obj, obj.connect(signal, handler)]);
    }
}

function teardownLayer(layer, holder, windowActor, log) {
    const destroyLater = () => GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
        layer.destroy();
        return GLib.SOURCE_REMOVE;
    });
    if (!windowActor || windowActor.get_parent() !== holder) {
        destroyLater();
        return;
    }
    let fallbackId = 0;
    const removedId = holder.connect('child-removed', (_holder, child) => {
        if (child !== windowActor)
            return;
        holder.disconnect(removedId);
        GLib.source_remove(fallbackId);
        destroyLater();
    });
    fallbackId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, TEARDOWN_FALLBACK_MS, () => {
        // Tiến trình không thoát kịp. Actor đã unmap (layer ẩn) nên trả về window_group là an toàn.
        holder.disconnect(removedId);
        log.warn('teardown fallback: returning window actor to window_group');
        holder.remove_child(windowActor);
        global.window_group.add_child(windowActor);
        destroyLater();
        return GLib.SOURCE_REMOVE;
    });
}
