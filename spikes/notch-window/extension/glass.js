// Lớp kính sau dải đáy của notch: blur nội dung phía sau (desktop, cửa sổ) đúng chỗ client báo qua stdout.
//
// Shell.BlurEffect chế độ BACKGROUND đọc framebuffer ngay sau actor, nên không bọc được trong effect offscreen
// (vd. shader cắt góc): khi đó nó đọc FBO rỗng. Góc bo dưới được xấp xỉ bằng các dải ngang thu hẹp theo cung tròn.
// Phần cung còn hở rất nhỏ và nằm dưới lớp tô mờ của client.
//
// Layer kính nằm ngay dưới layer notch và trên panelBox trong uiGroup (notch.js giữ thứ tự này).

import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';

const BLUR_RADIUS = 14;
const BLUR_BRIGHTNESS = 0.82;
const CORNER_BANDS = 4;

export class GlassLayer {
    constructor(notchLayer) {
        this._notchLayer = notchLayer;
        this._signals = [];
        this._rect = null;
        this._windowActor = null;
        this.layer = new Clutter.Actor({name: 'nusaGlassLayer', visible: false});
        this._pieces = [];
        for (let i = 0; i < CORNER_BANDS + 1; i++) {
            const piece = new Clutter.Actor({visible: false});
            piece.add_effect(new Shell.BlurEffect({
                mode: Shell.BlurMode.BACKGROUND,
                radius: BLUR_RADIUS,
                brightness: BLUR_BRIGHTNESS,
            }));
            this.layer.add_child(piece);
            this._pieces.push(piece);
        }
        for (const prop of ['translation-x', 'translation-y', 'visible'])
            this._connect(notchLayer, `notify::${prop}`, () => this._syncWithNotch());
    }

    // Window actor của notch đổi mỗi lần client respawn.
    setWindowActor(actor) {
        this._windowActor = actor;
        this._layout();
    }

    // rect = [x, y, w, h, r] trong toạ độ surface, hoặc null để tắt.
    update(rect) {
        this._rect = rect;
        this._layout();
    }

    destroy() {
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this.layer.destroy();
        this._pieces = [];
    }

    _syncWithNotch() {
        this.layer.translation_x = this._notchLayer.translation_x;
        this.layer.translation_y = this._notchLayer.translation_y;
        this.layer.visible = this._notchLayer.visible && this._rect !== null;
    }

    _layout() {
        const actor = this._windowActor;
        if (!this._rect || !actor) {
            this._pieces.forEach(p => p.hide());
            this._syncWithNotch();
            return;
        }
        const [x, y, w, h, r] = this._rect;
        const ox = actor.x + x;
        const oy = actor.y + y;
        const radius = Math.max(0, Math.min(r, h, w / 2));
        const bodyHeight = h - radius;
        this._setPiece(this._pieces[0], ox, oy, w, bodyHeight);
        const band = radius / CORNER_BANDS;
        for (let i = 0; i < CORNER_BANDS; i++) {
            // Lấy cạnh dưới của dải (chỗ cung hẹp nhất) để dải không lòi ra ngoài góc bo.
            const dy = (i + 1) * band;
            const inset = radius - Math.sqrt(Math.max(0, radius * radius - dy * dy));
            this._setPiece(this._pieces[i + 1], ox + inset, oy + bodyHeight + i * band, w - 2 * inset, band);
        }
        this._syncWithNotch();
    }

    _setPiece(piece, x, y, w, h) {
        if (w < 1 || h < 0.5) {
            piece.hide();
            return;
        }
        piece.set_position(Math.round(x), Math.round(y));
        piece.set_size(Math.round(w), Math.max(1, Math.round(h)));
        piece.show();
    }

    _connect(obj, signal, handler) {
        this._signals.push([obj, obj.connect(signal, handler)]);
    }
}
