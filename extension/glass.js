// Kính ở đáy notch (quyết định 9): blur nội dung phía sau đúng dải client báo qua tin `glass`.
//
// Ràng buộc S12: không dời dải blur theo từng khung animation (CPU shell +12 điểm khi thử trong spike).
// Client chỉ gửi dải khi panel đã đứng yên và gửi `null` ngay khi bắt đầu chuyển động. Ở đây: có dải
// thì fade-in, `null` thì ẩn ngay, không fade-out.
//
// Kính hiện bằng fade theo bậc (xem FADE_STEPS) để chi phí không tăng theo tần số quét.
//
// Shell.BlurEffect chế độ BACKGROUND đọc framebuffer ngay sau actor, nên không bọc được trong effect
// offscreen (vd. shader cắt góc). Thay vì nhiều dải actor xếp chồng làm lộ bậc và nhân đôi độ tối
// ở rìa chồng mí, dùng một actor duy nhất và cắt đầu ra trên framebuffer bằng `push_region_clip`
// theo cung bo góc dưới.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';

const BLUR_RADIUS = 14;
const BLUR_BRIGHTNESS = 0.82;
export const GLASS_FADE_IN_MS = 120;
// Fade theo bậc chứ không theo khung: mỗi lần đổi opacity là một lần blur lại (~1,6 ms CPU shell đo
// trong headless). Ease theo khung tốn 7 lần ở 60 Hz, 17 lần ở 144 Hz; 3 bậc thì luôn 3 lần.
const FADE_STEPS = 3;

const GlassActor = GObject.registerClass(
class GlassActor extends Clutter.Actor {
    _init() {
        // Không bao giờ vẽ qua offscreen: mặc định Clutter đưa actor có opacity < 255 vào FBO riêng
        // (AUTOMATIC_FOR_OPACITY), khi đó BlurEffect BACKGROUND đọc FBO rỗng thay vì màn hình và tốn
        // thêm một lượt vẽ mỗi khung fade. Tắt đi thì opacity truyền xuống thành paint opacity.
        super._init({name: 'nusaGlass', visible: false, opacity: 0, offscreen_redirect: 0});
        this._piece = null;
        this._cornerRadius = 0;
        this._clipKey = '';
        this._clipRegion = null;
    }

    setClipTarget(piece, cornerRadius) {
        this._piece = piece;
        if (!piece || this._cornerRadius !== cornerRadius) {
            this._cornerRadius = cornerRadius;
            this._clipKey = '';
            this._clipRegion = null;
        }
    }

    vfunc_paint(paintContext) {
        if (!this._piece?.visible)
            return;
        const fb = paintContext.get_framebuffer();
        const region = fb ? this._regionForFramebuffer(fb) : null;
        if (!region) {
            super.vfunc_paint(paintContext);
            return;
        }
        fb.push_region_clip(region);
        try {
            super.vfunc_paint(paintContext);
        } finally {
            fb.pop_clip();
        }
    }

    _regionForFramebuffer(fb) {
        const px0 = this._piece.x;
        const py0 = this._piece.y;
        const pwLogical = this._piece.width;
        const phLogical = this._piece.height;
        if (pwLogical < 1 || phLogical < 1)
            return null;

        const m = fb.get_modelview_matrix().multiply(fb.get_projection_matrix()).to_float();
        const vx = fb.get_viewport_x();
        const vy = fb.get_viewport_y();
        const vw = fb.get_viewport_width();
        const vh = fb.get_viewport_height();
        const project = (x, y) => {
            const w = x * m[3] + y * m[7] + m[15];
            if (!Number.isFinite(w) || Math.abs(w) < 1e-6)
                return null;
            return [
                vx + ((x * m[0] + y * m[4] + m[12]) / w + 1) * vw / 2,
                vy + (1 - (x * m[1] + y * m[5] + m[13]) / w) * vh / 2,
            ];
        };

        const p0 = project(px0, py0);
        const p1 = project(px0 + pwLogical, py0 + phLogical);
        if (!p0 || !p1)
            return null;

        const fx0 = Math.round(Math.min(p0[0], p1[0]));
        const fy0 = Math.round(Math.min(p0[1], p1[1]));
        const fx1 = Math.round(Math.max(p0[0], p1[0]));
        const fy1 = Math.round(Math.max(p0[1], p1[1]));
        const fw = fx1 - fx0;
        const fh = fy1 - fy0;
        if (fw < 1 || fh < 1)
            return null;

        const scaleY = fh / phLogical;
        const fr = Math.max(0, Math.min(this._cornerRadius * scaleY, fh, fw / 2));
        if (fr < 0.5)
            return null;

        const key = `${fx0},${fy0},${fw},${fh},${Math.round(fr * 4)}`;
        if (this._clipKey === key && this._clipRegion)
            return this._clipRegion;

        const rRows = Math.min(fh, Math.round(fr));
        const bodyH = fh - rRows;
        const region = Mtk.Region.create();
        if (bodyH > 0)
            region.union_rectangle(new Mtk.Rectangle({x: fx0, y: fy0, width: fw, height: bodyH}));
        for (let row = 0; row < rRows; row++) {
            const dy = (row + 0.5) - (rRows - fr);
            const inset = dy <= 0 ? 0 : Math.ceil(fr - Math.sqrt(Math.max(0, fr * fr - dy * dy)));
            const rw = fw - 2 * inset;
            if (rw >= 1)
                region.union_rectangle(new Mtk.Rectangle({x: fx0 + inset, y: fy0 + bodyH + row, width: rw, height: 1}));
        }
        this._clipKey = key;
        this._clipRegion = region;
        return region;
    }
});

export class GlassLayer {
    constructor() {
        this._rect = null;
        this._isEnabled = true;
        this._isDestroyed = false;
        this._windowActor = null;
        this._windowSignals = [];
        this._fadeSourceId = 0;
        this.actor = new GlassActor();
        this._actorDestroyId = this.actor.connect('destroy', () => {
            this._isDestroyed = true;
            this._actorDestroyId = 0;
            this._stopFade();
            this._unwatchWindow();
            this._windowActor = null;
            this._piece = null;
        });
        this._piece = new Clutter.Actor({visible: false, offscreen_redirect: 0});
        this._piece.add_effect(new Shell.BlurEffect({
            mode: Shell.BlurMode.BACKGROUND,
            radius: BLUR_RADIUS,
            brightness: BLUR_BRIGHTNESS,
        }));
        this.actor.add_child(this._piece);
    }

    /** Window actor của notch, đổi mỗi lần client respawn. null khi tiến trình chết. */
    setWindowActor(actor) {
        this._unwatchWindow();
        this._windowActor = actor;
        if (actor) {
            this._windowSignals = ['notify::x', 'notify::y'].map(signal =>
                actor.connect(signal, () => this._layout()));
            // Mutter destroy actor khi tiến trình chết: quên nó trước, không disconnect trên actor đã huỷ.
            this._windowSignals.push(actor.connect('destroy', () => {
                this._windowSignals = [];
                this._windowActor = null;
                this._apply(null);
            }));
        }
        this._apply(this._rect);
    }

    /** `[x, y, w, h, r]` trong toạ độ surface, hoặc null (đang chuyển động / không có kính). */
    update(rect) {
        this._apply(rect);
    }

    /** Khoá GSettings `glass`: tắt thì không blur, client vẫn tô gradient. */
    setEnabled(isEnabled) {
        this._isEnabled = isEnabled;
        this._apply(this._rect);
    }

    destroy() {
        if (this._isDestroyed)
            return;
        this._isDestroyed = true;
        if (this._actorDestroyId) {
            this.actor.disconnect(this._actorDestroyId);
            this._actorDestroyId = 0;
        }
        this._stopFade();
        this._unwatchWindow();
        this._windowActor = null;
        this.actor.setClipTarget(null, 0);
        this.actor.destroy();
        this._piece = null;
    }

    _apply(rect) {
        if (this._isDestroyed)
            return;
        const wasShown = this.actor.visible;
        this._rect = rect;
        const isShown = Boolean(rect && this._windowActor && this._isEnabled);
        if (!isShown) {
            this._stopFade();
            this.actor.opacity = 0;
            this.actor.hide();
            this.actor.setClipTarget(null, 0);
            this._piece?.hide();
            return;
        }
        this._layout();
        if (wasShown)
            return;
        this._fadeIn();
    }

    _fadeIn() {
        this._stopFade();
        let step = 1;
        const setStep = () => {
            this.actor.opacity = Math.round(255 * step / FADE_STEPS);
        };
        setStep();
        this.actor.show();
        this._fadeSourceId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, GLASS_FADE_IN_MS / (FADE_STEPS - 1), () => {
            if (this._isDestroyed) {
                this._fadeSourceId = 0;
                return GLib.SOURCE_REMOVE;
            }
            step++;
            setStep();
            if (step < FADE_STEPS)
                return GLib.SOURCE_CONTINUE;
            this._fadeSourceId = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    _stopFade() {
        if (this._fadeSourceId)
            GLib.source_remove(this._fadeSourceId);
        this._fadeSourceId = 0;
    }

    _layout() {
        if (this._isDestroyed || !this._rect || !this._windowActor || !this._piece)
            return;
        const [x, y, w, h, r] = this._rect;
        const ox = this._windowActor.x + x;
        const oy = this._windowActor.y + y;
        const x0 = Math.round(ox);
        const y0 = Math.round(oy);
        const x1 = Math.round(ox + w);
        const y1 = Math.round(oy + h);
        const pw = x1 - x0;
        const ph = y1 - y0;
        const radius = Math.max(0, Math.min(r, ph, pw / 2));
        this.actor.setClipTarget(this._piece, radius);
        if (pw < 1 || ph < 1) {
            this._piece.hide();
            return;
        }
        this._piece.set_position(x0, y0);
        this._piece.set_size(pw, ph);
        this._piece.show();
        this.actor.queue_redraw();
    }

    _unwatchWindow() {
        this._windowSignals.forEach(id => this._windowActor?.disconnect(id));
        this._windowSignals = [];
    }
}
