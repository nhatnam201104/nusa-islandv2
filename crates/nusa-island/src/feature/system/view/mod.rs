//! Lớp giao diện GTK4/GSK cho feature `system` (Mốc 3, T5–T7).
//!
//! Toàn bộ quy tắc CSS đều gắn tiền tố `.nusa-system` và chỉ nạp một lần cho mỗi `gdk::Display`
//! khi widget được dựng; không dùng `gtk::Button` (tuân thủ `SPEC §1.3`).

mod collapsed;
mod meters;
mod mixer;
mod output;

use std::cell::RefCell;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, pango};

use super::SystemHandle;
use crate::feature::HomeSlot;

pub(super) const CSS_ROOT: &str = "nusa-system";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

const CSS: &str = r#"
.nusa-system, .nusa-system label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  font-feature-settings: "tnum";
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-system image { color: rgba(255,255,255,0.86); -gtk-icon-shadow: none; }

.nusa-system .t11 { font-size: 13.75px; }
.nusa-system .t12 { font-size: 15px; }
.nusa-system .t13 { font-size: 16.25px; }
.nusa-system .t15 { font-size: 18.75px; }
.nusa-system .w5 { font-weight: 500; }
.nusa-system .w6 { font-weight: 600; }
.nusa-system .w7 { font-weight: 700; }

.nusa-system .dim, .nusa-system image.dim { color: rgba(255,255,255,0.55); }
.nusa-system .faint, .nusa-system image.faint { color: rgba(255,255,255,0.32); }
.nusa-system .green { color: #3ddc84; }
.nusa-system .amber { color: #f2b84b; }

.nusa-system.osd-bar, .nusa-system .osd-bar { padding-left: 16px; padding-right: 16px; }
.nusa-system .meter { background: rgba(255,255,255,0.055); border-radius: 17.5px; }
.nusa-system .divider { background: rgba(255,255,255,0.10); }
.nusa-system .mixer { background: rgba(255,255,255,0.07); border-radius: 999px; }
.nusa-system .mixer-fill { background: rgba(255,255,255,0.13); border-radius: 999px; }
.nusa-system .chip-dark { background: rgba(255,255,255,0.07); border-radius: 999px; }
.nusa-system .chip-strong { background: rgba(255,255,255,0.16); border-radius: 999px; }
.nusa-system .square-blue { background: #2f8cff; border-radius: 8.75px; }
.nusa-system .square-grey { background: rgba(255,255,255,0.08); border-radius: 8.75px; }

.nusa-system scrolledwindow,
.nusa-system scrolledwindow > viewport {
  background: none;
  border: none;
  box-shadow: none;
}
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

/// Nạp CSS `.nusa-system` đúng một lần cho `gdk::Display` của `widget`.
pub(super) fn install_css(widget: &impl IsA<gtk::Widget>) {
    let display = WidgetExt::display(widget);
    let already = INSTALLED_DISPLAYS.with(|list| {
        let mut list = list.borrow_mut();
        list.retain(|w| w.upgrade().is_some());
        if list.iter().any(|w| w.upgrade().as_ref() == Some(&display)) {
            return true;
        }
        list.push(display.downgrade());
        false
    });
    if already {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, CSS_PRIORITY);
}

/// Dựng thanh OSD thu gọn `312 × 34` (phủ toàn thân `LayerWidgets::CollapsedBar`).
pub(super) fn build_collapsed_bar(handle: SystemHandle) -> gtk::Widget {
    collapsed::build(handle)
}

/// Dựng màn chọn thiết bị đầu ra `View::MusicOutput` (`456 × 464` @ 1,25×, Mốc 3b).
pub(super) fn build_music_output(handle: SystemHandle) -> gtk::Widget {
    output::build(handle)
}

/// Dựng widget cho `HomeSlot::Mixer` hoặc `HomeSlot::Meters`.
pub(super) fn build_home_slot(slot: HomeSlot, handle: SystemHandle) -> Option<gtk::Widget> {
    match slot {
        HomeSlot::Mixer => Some(mixer::build(handle)),
        HomeSlot::Meters => Some(meters::build(handle)),
        _ => None,
    }
}

type DrawFn = Box<dyn Fn(&gtk::Snapshot, f64, f64)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct GskCanvas {
        pub(super) draw: RefCell<Option<DrawFn>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GskCanvas {
        const NAME: &'static str = "NusaSystemCanvas";
        type Type = super::GskCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for GskCanvas {}

    impl WidgetImpl for GskCanvas {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = f64::from(self.obj().width());
            let h = f64::from(self.obj().height());
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            if let Some(ref draw) = *self.draw.borrow() {
                draw(snapshot, w, h);
            }
        }
    }
}

glib::wrapper! {
    /// Widget vẽ trực tiếp bằng `gtk::Snapshot` / `gsk::PathBuilder`, chỉ vẽ lại khi `queue_draw()`.
    pub struct GskCanvas(ObjectSubclass<imp::GskCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl GskCanvas {
    pub(super) fn new(w: i32, h: i32, draw: impl Fn(&gtk::Snapshot, f64, f64) + 'static) -> Self {
        let obj: Self = glib::Object::new();
        if w > 0 || h > 0 {
            obj.set_size_request(w, h);
        }
        obj.imp().draw.replace(Some(Box::new(draw)));
        obj
    }

    pub(super) fn set_draw(&self, draw: impl Fn(&gtk::Snapshot, f64, f64) + 'static) {
        self.imp().draw.replace(Some(Box::new(draw)));
        self.queue_draw();
    }
}

pub(super) fn make_label(text: &str, classes: &[&str], xalign: f32, ellipsize: bool) -> gtk::Label {
    let lbl = gtk::Label::new(Some(text));
    lbl.set_xalign(xalign);
    lbl.set_yalign(0.5);
    for cls in classes {
        lbl.add_css_class(cls);
    }
    if ellipsize {
        lbl.set_ellipsize(pango::EllipsizeMode::End);
        lbl.set_single_line_mode(true);
        lbl.set_width_chars(1);
        lbl.set_max_width_chars(1);
    }
    lbl
}

pub(super) fn make_box(classes: &[&str]) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    for cls in classes {
        b.add_css_class(cls);
    }
    b
}

pub(super) fn place(
    fixed: &gtk::Fixed,
    widget: &impl IsA<gtk::Widget>,
    x: f64,
    y: f64,
    w: Option<f64>,
    h: Option<f64>,
) {
    if w.is_some() || h.is_some() {
        widget.set_size_request(
            w.map_or(-1, |v| v.round() as i32),
            h.map_or(-1, |v| v.round() as i32),
        );
    }
    fixed.put(widget, x, y);
}

pub(super) fn place_text(
    fixed: &gtk::Fixed,
    lbl: &gtk::Label,
    x: f64,
    center_y: f64,
    w: f64,
    line_h: f64,
) {
    place(fixed, lbl, x, center_y - line_h / 2.0, Some(w), Some(line_h));
}

pub(super) fn rgba(r: f32, g: f32, b: f32, a: f32) -> gdk::RGBA {
    gdk::RGBA::new(r, g, b, a)
}

pub(super) fn grect(x: f64, y: f64, w: f64, h: f64) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, w as f32, h as f32)
}

pub(super) fn pt(x: f64, y: f64) -> graphene::Point {
    graphene::Point::new(x as f32, y as f32)
}

pub(super) fn rounded_rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> gsk::RoundedRect {
    gsk::RoundedRect::from_rect(grect(x, y, w, h), r as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_strictly_scoped_and_avoids_button_rules() {
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() || !line.contains('{') {
                continue;
            }
            let selector_part = line.split('{').next().unwrap_or("");
            for sel in selector_part.split(',') {
                let trimmed = sel.trim();
                assert!(
                    trimmed.starts_with(".nusa-system"),
                    "selector không cô lập dưới .nusa-system: {trimmed}"
                );
                assert!(
                    !trimmed.contains("button"),
                    "không được dùng rule cho gtk::Button: {trimmed}"
                );
            }
        }
    }
}
