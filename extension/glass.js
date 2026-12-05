// Kính ở đáy notch (quyết định 9): blur nội dung phía sau đúng dải client báo qua tin `glass`.
//
// Ràng buộc S12: không dời dải blur theo từng khung animation (CPU shell +12 điểm khi thử trong spike).
// Client chỉ gửi dải khi panel đã đứng yên và gửi `null` ngay khi bắt đầu chuyển động. Ở đây: có dải
// thì fade-in, `null` thì ẩn ngay, không fade-out.
//
// Kính hiện bằng fade theo bậc (xem FADE_STEPS) để chi phí không tăng theo tần số quét.
//
// Shell.BlurEffect chế độ BACKGROUND đọc framebuffer ngay sau actor, nên không bọc được trong effect
// offscreen (vd. shader cắt góc). Góc bo dưới được xấp xỉ bằng các dải ngang thu hẹp theo cung tròn;
// phần cung còn hở rất nhỏ và nằm dưới lớp tô mờ của client.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

const BLUR_RADIUS = 14;
const BLUR_BRIGHTNESS = 0.82;
const CORNER_BANDS = 4;
export const GLASS_FADE_IN_MS = 120;
// Fade theo bậc chứ không theo khung: mỗi lần đổi opacity là một lần blur lại (~1,6 ms CPU shell đo
// trong headless). Ease theo khung tốn 7 lần ở 60 Hz, 17 lần ở 144 Hz; 3 bậc thì luôn 3 lần.
const FADE_STEPS = 3;

export class GlassLayer {
    constructor() {
        this._rect = null;
        this._isEnabled = true;
        this._windowActor = null;
        this._windowSignals = [];
        this._fadeSourceId = 0;
        // Không bao giờ vẽ qua offscreen: mặc định Clutter đưa actor có opacity < 255 vào FBO riêng
        // (AUTOMATIC_FOR_OPACITY), khi đó BlurEffect BACKGROUND đọc FBO rỗng thay vì màn hình và tốn
        // thêm một lượt vẽ mỗi khung fade. Tắt đi thì opacity truyền xuống thành paint opacity.
        this.actor = new Clutter.Actor({name: 'nusaGlass', visible: false, opacity: 0, offscreen_redirect: 0});
        this._pieces = Array.from({length: CORNER_BANDS + 1}, () => {
            const piece = new Clutter.Actor({visible: false, offscreen_redirect: 0});
            piece.add_effect(new Shell.BlurEffect({
                mode: Shell.BlurMode.BACKGROUND,
                radius: BLUR_RADIUS,
                brightness: BLUR_BRIGHTNESS,
            }));
            this.actor.add_child(piece);
            return piece;
        });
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
        this._stopFade();
        this._unwatchWindow();
        this._windowActor = null;
        this.actor.destroy();
        this._pieces = [];
    }

    _apply(rect) {
        const wasShown = this.actor.visible;
        this._rect = rect;
        const isShown = Boolean(rect && this._windowActor && this._isEnabled);
        if (!isShown) {
            this._stopFade();
            this.actor.opacity = 0;
            this.actor.hide();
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
        if (!this._rect || !this._windowActor)
            return;
        const [x, y, w, h, r] = this._rect;
        const ox = this._windowActor.x + x;
        const oy = this._windowActor.y + y;
        const radius = Math.max(0, Math.min(r, h, w / 2));
        const bodyHeight = h - radius;
        setPiece(this._pieces[0], ox, oy, w, bodyHeight);
        const band = radius / CORNER_BANDS;
        for (let i = 0; i < CORNER_BANDS; i++) {
            // Lấy cạnh dưới của dải (chỗ cung hẹp nhất) để dải không lòi ra ngoài góc bo.
            const dy = (i + 1) * band;
            const inset = radius - Math.sqrt(Math.max(0, radius * radius - dy * dy));
            setPiece(this._pieces[i + 1], ox + inset, oy + bodyHeight + i * band, w - 2 * inset, band);
        }
    }

    _unwatchWindow() {
        this._windowSignals.forEach(id => this._windowActor?.disconnect(id));
        this._windowSignals = [];
    }
}

function setPiece(piece, x, y, w, h) {
    if (w < 1 || h < 0.5) {
        piece.hide();
        return;
    }
    piece.set_position(Math.round(x), Math.round(y));
    piece.set_size(Math.round(w), Math.max(1, Math.round(h)));
    piece.show();
}
