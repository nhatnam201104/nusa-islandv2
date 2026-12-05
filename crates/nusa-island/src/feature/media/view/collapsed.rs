//! Nội dung dạng thu gọn của feature `media` (Mốc 2, T2 & T7):
//! - Bên trái: ảnh bìa `21 × 21` (`radius_ratio = 0.24`), căn giữa trong vùng `34 × 34` (lề ~6,5 px).
//! - Bên phải: sóng nhạc 3 cột `10 × 10` kèm `margin_end = 4` (căn giữa trong `34 × 34` tạo lề phải 14 px ở `h=34`, 13 px khi ghép thanh `h=32`).
//! - Timer sóng 4 fps (250 ms) chỉ chạy khi `status == Playing && collapsed_active && visible`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use super::super::Media;
use super::super::gesture::ScrollAccumulator;
use super::super::mpris::PlaybackStatus;
use super::parts::ArtWidget;
use super::{CSS_ROOT, attach_scroll_controller, ensure_css};
use crate::feature::CollapsedParts;

const ART_SIZE: i32 = 21;
const ART_RADIUS_RATIO: f64 = 0.24;
const WAVE_SIZE: i32 = 10;
const WAVE_RIGHT_MARGIN: i32 = 4;
const WAVE_INTERVAL_MS: u64 = 250;
const RESTING_LEVELS: [f64; 3] = [0.25, 0.35, 0.25];

/// Bảng chu kỳ sóng giả 3 cột (4 fps), bước nhảy rõ và tránh cấp phát bộ nhớ mỗi khung.
const WAVE_FRAMES: &[[f64; 3]] = &[
    [0.55, 0.92, 0.60],
    [0.82, 0.45, 0.88],
    [0.40, 0.78, 0.50],
    [0.90, 0.62, 0.95],
    [0.65, 0.96, 0.42],
    [0.48, 0.55, 0.85],
    [0.86, 0.80, 0.38],
    [0.58, 0.42, 0.76],
];

mod wave_imp {
    use super::*;

    pub struct WaveWidget {
        pub(super) levels: Cell<[f64; 3]>,
    }

    impl Default for WaveWidget {
        fn default() -> Self {
            Self {
                levels: Cell::new(RESTING_LEVELS),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WaveWidget {
        const NAME: &'static str = "NusaMediaWaveWidget";
        type Type = super::WaveWidget;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for WaveWidget {}

    impl WidgetImpl for WaveWidget {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj().width() as f32;
            let h = self.obj().height() as f32;
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let levels = self.levels.get();
            let bar_w = (w / 5.0).max(1.5);
            let color = gdk::RGBA::new(1.0, 1.0, 1.0, 0.85);
            let radius = bar_w * 0.5;
            for (i, level) in levels.iter().enumerate() {
                let bh = (h * (*level as f32)).max(bar_w).min(h);
                let x = (i as f32) * bar_w * 2.0;
                let y = (h - bh) * 0.5;
                let rect = graphene::Rect::new(x, y, bar_w, bh);
                let rr = gsk::RoundedRect::from_rect(rect, radius);
                snapshot.push_rounded_clip(&rr);
                snapshot.append_color(&color, &rect);
                snapshot.pop();
            }
        }
    }
}

glib::wrapper! {
    /// Widget sóng nhạc 3 cột `10 × 10` (Mốc 2, T2 & Q4).
    pub struct WaveWidget(ObjectSubclass<wave_imp::WaveWidget>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl WaveWidget {
    fn new() -> Self {
        let obj: Self = glib::Object::new();
        obj.set_size_request(WAVE_SIZE, WAVE_SIZE);
        obj.set_margin_end(WAVE_RIGHT_MARGIN);
        obj
    }

    fn set_levels(&self, next: [f64; 3]) {
        if self.imp().levels.get() != next {
            self.imp().levels.set(next);
            self.queue_draw();
        }
    }
}

/// Dựng cặp widget trái/phải của dạng thu gọn media.
pub(in crate::feature::media) fn build(media: &Media) -> CollapsedParts {
    let art = ArtWidget::new(ART_SIZE, ART_RADIUS_RATIO);
    art.add_css_class(CSS_ROOT);
    ensure_css(&art);

    let wave = WaveWidget::new();
    wave.add_css_class(CSS_ROOT);

    let snap = media.snapshot();
    art.set_art_path(snap.art_path.as_deref());

    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let frame_idx = Rc::new(Cell::new(0usize));

    let sync_wave_timer = {
        let media = media.clone();
        let timer = Rc::clone(&timer);
        let frame_idx = Rc::clone(&frame_idx);
        let wave_weak = wave.downgrade();
        Rc::new(move || {
            let Some(wave) = wave_weak.upgrade() else {
                if let Some(id) = timer.borrow_mut().take() {
                    id.remove();
                }
                return;
            };
            let lc = media.lifecycle();
            let playing = media.snapshot().status == PlaybackStatus::Playing;
            let should_run = playing && lc.collapsed_active && lc.visible;

            if should_run {
                if timer.borrow().is_none() {
                    let idx = frame_idx.get() % WAVE_FRAMES.len();
                    wave.set_levels(WAVE_FRAMES[idx]);
                    let wave_tick = wave.downgrade();
                    let timer_tick = Rc::clone(&timer);
                    let idx_tick = Rc::clone(&frame_idx);
                    let id = glib::timeout_add_local(
                        Duration::from_millis(WAVE_INTERVAL_MS),
                        move || {
                            let Some(w) = wave_tick.upgrade() else {
                                timer_tick.borrow_mut().take();
                                return glib::ControlFlow::Break;
                            };
                            let next = (idx_tick.get() + 1) % WAVE_FRAMES.len();
                            idx_tick.set(next);
                            w.set_levels(WAVE_FRAMES[next]);
                            glib::ControlFlow::Continue
                        },
                    );
                    *timer.borrow_mut() = Some(id);
                }
            } else {
                if let Some(id) = timer.borrow_mut().take() {
                    id.remove();
                }
                wave.set_levels(RESTING_LEVELS);
            }
        })
    };

    // Dọn sạch timer nếu widget bị huỷ.
    let timer_destroy = Rc::clone(&timer);
    wave.connect_destroy(move |_| {
        if let Some(id) = timer_destroy.borrow_mut().take() {
            id.remove();
        }
    });

    // Cập nhật ảnh bìa và trạng thái sóng khi có tin MPRIS mới.
    let art_weak = art.downgrade();
    let sync_on_state = Rc::clone(&sync_wave_timer);
    media.on_state_change(move |snap| {
        if let Some(art) = art_weak.upgrade() {
            art.set_art_path(snap.art_path.as_deref());
        }
        sync_on_state();
    });

    // Bật/tắt timer sóng theo vòng đời hiển thị (Q4).
    let sync_on_lc = Rc::clone(&sync_wave_timer);
    media.on_lifecycle_change(move |_| {
        sync_on_lc();
    });

    sync_wave_timer();

    // Cuộn đổi bài trên cả ảnh bìa trái và sóng nhạc phải khi media giữ activity.
    let scroll_acc = Rc::new(RefCell::new(ScrollAccumulator::new()));
    attach_scroll_controller(&art, media.clone(), Rc::clone(&scroll_acc), true);
    attach_scroll_controller(&wave, media.clone(), scroll_acc, true);

    CollapsedParts {
        left: art.upcast(),
        right: wave.upcast(),
    }
}
