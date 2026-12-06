//! Cửa sổ notch: surface trong suốt cố định, không nền theme, input region theo hình đích (S11).

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk, glib};

use crate::feature::FeatureId;
use crate::layout::Layer;
use crate::metrics::{SURFACE_HEIGHT, SURFACE_WIDTH};
use crate::model::Model;
use crate::shape::Rect;
use crate::tabs::{TabBar, TabStep};

use super::content::ContentHooks;
use super::stage::{Stage, StageHooks, Target};

const TITLE: &str = "nusa-island-notch";
const CSS_CLASS: &str = "nusa-notch";
/// Theme người dùng nạp CSS ở mức USER (800) và tô `.background` (khối xám, bẫy 5 của spike).
/// CSS của app phải ở trên mức đó.
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;
const CSS: &str = "window.nusa-notch { background: none; box-shadow: none; border: none; }";

/// Thao tác chuột người dùng, do `app` xử lý qua `Model`.
pub struct PointerHooks {
    pub on_click: Box<dyn Fn(f64, f64)>,
    pub on_enter: Box<dyn Fn()>,
    pub on_leave: Box<dyn Fn()>,
    pub on_motion: Box<dyn Fn(f64, f64) -> bool>,
    pub on_step_tab: Box<dyn Fn(TabStep)>,
}

pub struct NotchWindow {
    window: gtk::ApplicationWindow,
    stage: Stage,
    /// Vùng click hiện tại, dùng chung với handler `layout` của surface.
    input_rects: Rc<RefCell<Vec<Rect>>>,
}

impl NotchWindow {
    pub fn new(
        app: &gtk::Application,
        tabs: TabBar,
        collapsed_widths: [Option<f64>; FeatureId::COUNT],
        stage_hooks: StageHooks,
        content_hooks: ContentHooks,
        pointer: PointerHooks,
    ) -> Self {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(TITLE)
            .decorated(false)
            .resizable(false)
            .default_width(SURFACE_WIDTH as i32)
            .default_height(SURFACE_HEIGHT as i32)
            .build();
        window.remove_css_class("background");
        window.add_css_class(CSS_CLASS);
        install_css(&window);

        let stage = Stage::new(tabs, collapsed_widths, stage_hooks, content_hooks);
        window.set_child(Some(&stage));
        attach_pointer(&window, &stage, pointer);

        let input_rects = Rc::new(RefCell::new(
            Model::new()
                .with_tabs(tabs)
                .with_collapsed_widths(collapsed_widths)
                .input_rects(),
        ));
        reapply_input_region_on_layout(&window, Rc::clone(&input_rects));
        Self {
            window,
            stage,
            input_rects,
        }
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn window(&self) -> &gtk::ApplicationWindow {
        &self.window
    }

    /// Đồng bộ hình vẽ, nội dung (`layer`, từ `Model::content_layer`) và vùng click với trạng thái mới.
    pub fn apply(&self, model: &Model, layer: Option<Layer>) {
        self.stage.set_target(Target {
            outline: model.target_outline(),
            is_tabbar_shown: model.is_tabbar_shown(),
            layer,
            dock: model.dock(),
            active_view: model.last_view(),
            home_width: model.home_layout().panel_size().width,
        });
        if !model.is_visible() {
            self.stage.finish();
        }
        self.input_rects.replace(model.input_rects());
        set_input_region(&self.window, &self.input_rects.borrow());
    }
}

fn install_css(window: &gtk::ApplicationWindow) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(window),
        &provider,
        CSS_PRIORITY,
    );
}

fn attach_pointer(window: &gtk::ApplicationWindow, stage: &Stage, hooks: PointerHooks) {
    let PointerHooks {
        on_click,
        on_enter,
        on_leave,
        on_motion,
        on_step_tab,
    } = hooks;
    let click = gtk::GestureClick::new();
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed(move |_, _, x, y| on_click(x, y));
    stage.add_controller(click);

    let motion = gtk::EventControllerMotion::new();
    let stage_motion = stage.clone();
    let stage_leave = stage.clone();
    motion.connect_enter(move |_, _, _| on_enter());
    motion.connect_motion(move |_, x, y| {
        stage_motion.set_cursor_from_name(on_motion(x, y).then_some("pointer"));
    });
    motion.connect_leave(move |_| {
        stage_leave.set_cursor_from_name(None);
        on_leave();
    });
    window.add_controller(motion);

    let key = gtk::EventControllerKey::new();
    key.set_propagation_phase(gtk::PropagationPhase::Capture);
    let key_window = window.clone();
    key.connect_key_pressed(move |_, keyval, _, state| {
        let mods = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::SHIFT_MASK;
        if state.intersects(mods) {
            return glib::Propagation::Proceed;
        }
        if let Some(focus) = GtkWindowExt::focus(&key_window)
            && (focus.is::<gtk::Text>()
                || focus.is::<gtk::Editable>()
                || focus.ancestor(gtk::Editable::static_type()).is_some())
        {
            return glib::Propagation::Proceed;
        }
        match keyval {
            gdk::Key::Left | gdk::Key::KP_Left => {
                on_step_tab(TabStep::Prev);
                glib::Propagation::Stop
            }
            gdk::Key::Right | gdk::Key::KP_Right => {
                on_step_tab(TabStep::Next);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });
    window.add_controller(key);
}

/// GTK có thể đặt lại input region sau mỗi lần layout surface, nên áp lại mỗi lần.
fn reapply_input_region_on_layout(window: &gtk::ApplicationWindow, rects: Rc<RefCell<Vec<Rect>>>) {
    window.connect_realize(move |window| {
        let Some(surface) = window.surface() else {
            return;
        };
        let (layout_window, layout_rects) = (window.clone(), Rc::clone(&rects));
        surface.connect_layout(move |_, _, _| {
            set_input_region(&layout_window, &layout_rects.borrow())
        });
        set_input_region(window, &rects.borrow());
    });
}

fn to_int_rect(r: &Rect) -> cairo::RectangleInt {
    let (x, y) = (r.x.floor(), r.y.floor());
    let (right, bottom) = ((r.x + r.w).ceil(), (r.y + r.h).ceil());
    cairo::RectangleInt::new(x as i32, y as i32, (right - x) as i32, (bottom - y) as i32)
}

/// Vùng rỗng nghĩa là mọi click xuyên qua (khi ẩn hẳn).
fn set_input_region(window: &gtk::ApplicationWindow, rects: &[Rect]) {
    let Some(surface) = window.surface() else {
        return;
    };
    let rects: Vec<cairo::RectangleInt> = rects.iter().map(to_int_rect).collect();
    surface.set_input_region(Some(&cairo::Region::create_rectangles(&rects)));
}
