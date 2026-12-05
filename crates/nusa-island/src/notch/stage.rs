//! Widget vẽ notch. Chạy tween theo frame clock, chỉ tick khi đang chuyển động (ngân sách nhàn rỗi).

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::metrics::{SURFACE_HEIGHT, SURFACE_WIDTH};
use crate::model::GlassReport;
use crate::motion::Tween;
use crate::protocol::Outbound;
use crate::shape::Outline;

use super::paint;

/// Frame clock tính bằng micro giây.
const MICROS_PER_SECOND: f64 = 1_000_000.0;

/// Callback ra ngoài: tin `glass` cần gửi, và báo đã dừng hẳn (cho chế độ chụp ảnh debug).
pub struct StageHooks {
    pub on_send: Box<dyn Fn(Outbound)>,
    pub on_rest: Box<dyn Fn()>,
}

#[derive(Clone, Copy)]
struct Anim {
    outline: Tween<Outline>,
    tab_alpha: Tween<f64>,
    glass: GlassReport,
}

impl Default for Anim {
    fn default() -> Self {
        Self {
            outline: Tween::settled(Outline::hidden()),
            tab_alpha: Tween::settled(0.0),
            glass: GlassReport::default(),
        }
    }
}

impl Anim {
    fn is_resting(&self) -> bool {
        self.outline.is_resting() && self.tab_alpha.is_resting()
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Stage {
        pub(super) anim: Cell<Anim>,
        pub(super) tick: RefCell<Option<gtk::TickCallbackId>>,
        pub(super) last_frame_us: Cell<Option<i64>>,
        pub(super) hooks: RefCell<Option<StageHooks>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stage {
        const NAME: &'static str = "NusaNotchStage";
        type Type = super::Stage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Stage {}

    impl WidgetImpl for Stage {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let anim = self.anim.get();
            let outline = anim.outline.value();
            paint::draw_clear_surface(snapshot, SURFACE_WIDTH, SURFACE_HEIGHT);
            paint::draw_outline(snapshot, &outline);
            paint::draw_tabbar(snapshot, &outline, anim.tab_alpha.value());
        }
    }
}

glib::wrapper! {
    pub struct Stage(ObjectSubclass<imp::Stage>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Stage {
    pub fn new(hooks: StageHooks) -> Self {
        let stage: Self = glib::Object::new();
        stage.set_size_request(SURFACE_WIDTH as i32, SURFACE_HEIGHT as i32);
        stage.imp().hooks.replace(Some(hooks));
        stage
    }

    /// Chạy tới hình đích mới. Cùng đích thì không làm gì.
    pub fn set_target(&self, outline: Outline, is_tabbar_shown: bool) {
        let anim = self.imp().anim.get();
        let next = Anim {
            outline: anim.outline.retarget(outline),
            tab_alpha: anim
                .tab_alpha
                .retarget(if is_tabbar_shown { 1.0 } else { 0.0 }),
            ..anim
        };
        self.imp().anim.set(next);
        self.report_glass();
        if !next.is_resting() {
            self.start_ticking();
        }
    }

    /// Nhảy thẳng tới đích và dừng tick (layer bị ẩn: không tốn khung nào).
    pub fn finish(&self) {
        let anim = self.imp().anim.get();
        self.imp().anim.set(Anim {
            outline: Tween::settled(anim.outline.target()),
            tab_alpha: Tween::settled(anim.tab_alpha.target()),
            ..anim
        });
        self.stop_ticking();
        self.report_glass();
        self.queue_draw();
    }

    fn start_ticking(&self) {
        if self.imp().tick.borrow().is_some() {
            return;
        }
        self.imp().last_frame_us.set(None);
        let id = self.add_tick_callback(|stage, clock| stage.on_tick(clock.frame_time()));
        self.imp().tick.replace(Some(id));
    }

    fn stop_ticking(&self) {
        if let Some(id) = self.imp().tick.take() {
            id.remove();
        }
        self.imp().last_frame_us.set(None);
    }

    fn on_tick(&self, frame_us: i64) -> glib::ControlFlow {
        let imp = self.imp();
        // Khung đầu chỉ lấy mốc thời gian; khung sau mới cộng thời gian thật đã trôi.
        let dt = imp
            .last_frame_us
            .replace(Some(frame_us))
            .map_or(0.0, |last| (frame_us - last) as f64 / MICROS_PER_SECOND);
        let anim = imp.anim.get();
        let next = Anim {
            outline: anim.outline.advance(dt),
            tab_alpha: anim.tab_alpha.advance(dt),
            ..anim
        };
        imp.anim.set(next);
        self.queue_draw();
        self.report_glass();
        if !next.is_resting() {
            return glib::ControlFlow::Continue;
        }
        // Trả Break thì GTK tự gỡ callback; chỉ quên id, không gọi remove() lần nữa.
        imp.tick.take();
        imp.last_frame_us.set(None);
        if let Some(hooks) = imp.hooks.borrow().as_ref() {
            (hooks.on_rest)();
        }
        glib::ControlFlow::Break
    }

    fn report_glass(&self) {
        let imp = self.imp();
        let anim = imp.anim.get();
        let (glass, msg) = anim.glass.update(anim.is_resting(), &anim.outline.value());
        imp.anim.set(Anim { glass, ..anim });
        if let (Some(msg), Some(hooks)) = (msg, imp.hooks.borrow().as_ref()) {
            (hooks.on_send)(msg);
        }
    }
}
