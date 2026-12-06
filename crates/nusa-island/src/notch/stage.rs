//! Widget vẽ notch và chứa nội dung của feature. Chạy tween theo frame clock, chỉ tick khi đang
//! chuyển động (ngân sách nhàn rỗi). Nội dung cắt theo hình notch, đổi lớp bằng cross-fade (T5).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::crossfade::CrossFade;
use crate::feature::FeatureId;
use crate::layout::{self, Layer};
use crate::metrics::{SURFACE_HEIGHT, SURFACE_WIDTH, View};
use crate::model::GlassReport;
use crate::motion::Tween;
use crate::protocol::{DockSize, Outbound};
use crate::shape::Outline;
use crate::tabs::TabBar;

use super::content::{ContentHooks, Layers};
use super::{paint, tabbar};

/// Frame clock tính bằng micro giây.
const MICROS_PER_SECOND: f64 = 1_000_000.0;

/// Callback ra ngoài: tin `glass` cần gửi; báo đã dừng hẳn và báo từng khung chuyển động (cho
/// chế độ chụp ảnh debug).
pub struct StageHooks {
    pub on_send: Box<dyn Fn(Outbound)>,
    pub on_rest: Box<dyn Fn()>,
    pub on_frame: Box<dyn Fn()>,
}

/// Đích của stage, lấy từ `Model`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub outline: Outline,
    pub is_tabbar_shown: bool,
    pub layer: Option<Layer>,
    pub dock: Option<DockSize>,
    pub active_view: View,
    pub home_width: f64,
}

#[derive(Clone, Copy)]
struct Anim {
    outline: Tween<Outline>,
    tab_alpha: Tween<f64>,
    content: CrossFade<Layer>,
    glass: GlassReport,
}

impl Default for Anim {
    fn default() -> Self {
        Self {
            outline: Tween::settled(Outline::hidden()),
            tab_alpha: Tween::settled(0.0),
            content: CrossFade::settled(None),
            glass: GlassReport::default(),
        }
    }
}

impl Anim {
    fn is_resting(&self) -> bool {
        self.outline.is_resting() && self.tab_alpha.is_resting() && self.content.is_resting()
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
        pub(super) content_hooks: RefCell<Option<Rc<ContentHooks>>>,
        pub(super) layers: RefCell<Layers>,
        /// Trạng thái ghép thanh gần nhất (`None`: chưa đặt; `Some(dock)`: giá trị từ `Model`).
        pub(super) dock: Cell<Option<Option<DockSize>>>,
        /// Bề rộng thu gọn riêng của từng feature, cố định từ lúc dựng host.
        pub(super) collapsed_widths: Cell<[Option<f64>; FeatureId::COUNT]>,
        pub(super) tabs: Cell<TabBar>,
        pub(super) active_view: Cell<Option<View>>,
        pub(super) home_width: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stage {
        const NAME: &'static str = "NusaNotchStage";
        type Type = super::Stage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Stage {
        fn dispose(&self) {
            self.layers.borrow_mut().clear();
        }
    }

    impl WidgetImpl for Stage {
        fn size_allocate(&self, _width: i32, _height: i32, _baseline: i32) {
            let dock = self.dock.get().flatten();
            let widths = self.collapsed_widths.get();
            let home_width = self.home_width.get();
            self.layers
                .borrow()
                .allocate(home_width, |id| layout::collapsed_outline(dock, widths[id.index()]));
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let anim = self.anim.get();
            let outline = anim.outline.value();
            paint::draw_clear_surface(snapshot, SURFACE_WIDTH, SURFACE_HEIGHT);
            paint::draw_outline(snapshot, &outline);
            self.snapshot_content(snapshot, &anim, &outline);
            paint::draw_rim(snapshot, &outline);
            let active = self.active_view.get().unwrap_or(View::Home);
            tabbar::draw(
                snapshot,
                self.obj().upcast_ref(),
                &self.tabs.get(),
                active,
                &outline,
                anim.tab_alpha.value(),
            );
        }
    }

    impl Stage {
        /// Lớp đang mờ đi vẽ trước, lớp đích đè lên.
        fn snapshot_content(&self, snapshot: &gtk::Snapshot, anim: &Anim, outline: &Outline) {
            let shown: Vec<(Layer, f64)> = anim
                .content
                .members()
                .into_iter()
                .rev()
                .map(|layer| (layer, anim.content.opacity(layer)))
                .filter(|&(_, alpha)| alpha > 0.0)
                .collect();
            if shown.is_empty() || !outline.is_drawable() {
                return;
            }
            let layers = self.layers.borrow();
            paint::push_content_clip(snapshot, outline, anim.outline.is_resting());
            for (layer, alpha) in shown {
                snapshot.push_opacity(alpha);
                for w in layers.widgets(layer) {
                    self.obj().snapshot_child(w, snapshot);
                }
                snapshot.pop();
            }
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Stage(ObjectSubclass<imp::Stage>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Stage {
    pub fn new(
        tabs: TabBar,
        collapsed_widths: [Option<f64>; FeatureId::COUNT],
        hooks: StageHooks,
        content: ContentHooks,
    ) -> Self {
        let stage: Self = glib::Object::new();
        stage.set_size_request(SURFACE_WIDTH as i32, SURFACE_HEIGHT as i32);
        stage.imp().tabs.set(tabs);
        stage.imp().collapsed_widths.set(collapsed_widths);
        stage.imp().home_width.set(View::Home.size().width);
        stage.imp().hooks.replace(Some(hooks));
        stage.imp().content_hooks.replace(Some(Rc::new(content)));
        stage
    }

    /// Chạy tới hình đích và lớp nội dung mới. Cùng đích thì không làm gì.
    pub fn set_target(&self, target: Target) {
        let imp = self.imp();
        self.ensure_built(target.layer);
        if imp.dock.replace(Some(target.dock)) != Some(target.dock) {
            self.queue_allocate();
        }
        if (imp.home_width.replace(target.home_width) - target.home_width).abs() > f64::EPSILON {
            self.queue_allocate();
        }
        if imp.active_view.replace(Some(target.active_view)) != Some(target.active_view) {
            self.queue_draw();
        }
        let anim = imp.anim.get();
        let current_outline = anim.outline.value();
        let seed_outline = if !current_outline.is_drawable() && !target.is_tabbar_shown {
            Tween::settled(Outline {
                width: target.outline.width,
                ..current_outline
            })
        } else {
            anim.outline
        };
        let next = Anim {
            outline: seed_outline.retarget(target.outline),
            tab_alpha: anim
                .tab_alpha
                .retarget(if target.is_tabbar_shown { 1.0 } else { 0.0 }),
            content: anim.content.retarget(target.layer),
            ..anim
        };
        imp.anim.set(next);
        self.sync_members(&anim.content.members());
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
            content: anim.content.finish(),
            ..anim
        });
        self.sync_members(&anim.content.members());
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
            content: anim.content.advance(dt),
            ..anim
        };
        imp.anim.set(next);
        self.sync_members(&anim.content.members());
        self.queue_draw();
        self.report_glass();
        if !next.is_resting() {
            if let Some(hooks) = imp.hooks.borrow().as_ref() {
                (hooks.on_frame)();
            }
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

    /// Dựng widget của lớp ở lần đầu nó được cần. Hook gọi ngoài mọi `borrow` vì feature có thể
    /// gọi ngược vào Controller (ví dụ `Ports::select`) trong lúc dựng.
    fn ensure_built(&self, layer: Option<Layer>) {
        let imp = self.imp();
        let Some(layer) = layer.filter(|&l| !imp.layers.borrow().is_built(l)) else {
            return;
        };
        let Some(hooks) = imp.content_hooks.borrow().clone() else {
            return;
        };
        let widgets = (hooks.build)(layer);
        if imp.layers.borrow().is_built(layer) {
            return;
        }
        imp.layers
            .borrow_mut()
            .insert(layer, widgets, self.upcast_ref());
        self.queue_allocate();
    }

    /// Lớp vào/ra khỏi cross-fade: hiện/ẩn widget và báo feature (`set_active`).
    fn sync_members(&self, before: &[Layer]) {
        let imp = self.imp();
        let after = imp.anim.get().content.members();
        let changes = layout::member_changes(before, &after);
        if changes.is_empty() {
            return;
        }
        imp.layers.borrow().show_only(&after);
        self.queue_draw();
        let Some(hooks) = imp.content_hooks.borrow().clone() else {
            return;
        };
        for (layer, on) in changes {
            (hooks.on_active)(layer, on);
        }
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
