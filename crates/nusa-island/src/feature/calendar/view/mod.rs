//! Tầng giao diện GTK4/GSK cho feature `calendar` (Mốc 6a):
//! - `HomeSlot::Timer` (`322 × 183 px`), `HomeSlot::Week` (`280 × 183 px`)
//! - `View::Calendar` (`625 × 310 px`)
//! - `build_collapsed_bar` (thông báo hết giờ Pomodoro)
//!
//! Tuân thủ quy tắc kiến trúc: 0 `gtk::Button`, CSS cô lập hoàn toàn dưới `.nusa-calendar` ở
//! `STYLE_PROVIDER_PRIORITY_USER + 1`, mọi số đo qua `PT_SCALE = 1.25`.

mod calendar;
mod collapsed;
mod timer_slot;
mod week_slot;

use std::cell::RefCell;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, pango};

use super::Calendar;
use crate::feature::HomeSlot;
use crate::metrics::View;

pub(super) const CSS_ROOT: &str = "nusa-calendar";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

const CSS: &str = r#"
.nusa-calendar, .nusa-calendar label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  font-feature-settings: "tnum";
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-calendar image {
  color: rgba(255, 255, 255, 0.86);
  -gtk-icon-shadow: none;
}
.nusa-calendar .t9  { font-size: 11.25px; }
.nusa-calendar .t10 { font-size: 12.5px; }
.nusa-calendar .t11 { font-size: 13.75px; }
.nusa-calendar .t12 { font-size: 15px; }
.nusa-calendar .t13 { font-size: 16.25px; }
.nusa-calendar .t14 { font-size: 17.5px; }
.nusa-calendar .t15 { font-size: 18.75px; }
.nusa-calendar .t22 { font-size: 27.5px; }
.nusa-calendar .t30 { font-size: 37.5px; }
.nusa-calendar .w5  { font-weight: 500; }
.nusa-calendar .w6  { font-weight: 600; }
.nusa-calendar .w7  { font-weight: 700; }
.nusa-calendar .w8  { font-weight: 800; }
.nusa-calendar .tight { letter-spacing: -0.375px; }
.nusa-calendar .caps  { letter-spacing: 0.25px; }

.nusa-calendar .dim,   .nusa-calendar image.dim   { color: rgba(255, 255, 255, 0.55); }
.nusa-calendar .faint, .nusa-calendar image.faint { color: rgba(255, 255, 255, 0.32); }
.nusa-calendar .ghost, .nusa-calendar image.ghost { color: rgba(255, 255, 255, 0.18); }
.nusa-calendar .orange, .nusa-calendar image.orange { color: #ff9f1c; }
.nusa-calendar .blue,   .nusa-calendar image.blue   { color: #2f8cff; }
.nusa-calendar .red,    .nusa-calendar image.red    { color: #ff4f45; }
.nusa-calendar .red-soft { color: rgba(255, 79, 69, 0.72); }

.nusa-calendar .chip { background: rgba(255, 255, 255, 0.10); border-radius: 999px; }
.nusa-calendar .chip:hover { background: rgba(255, 255, 255, 0.18); }
.nusa-calendar .chip-orange { background: rgba(255, 159, 28, 0.20); border-radius: 999px; }
.nusa-calendar .chip-orange:hover { background: rgba(255, 159, 28, 0.30); }
.nusa-calendar .chip-red { background: rgba(255, 79, 69, 0.16); border-radius: 999px; }
.nusa-calendar .chip-red:hover { background: rgba(255, 79, 69, 0.26); }
.nusa-calendar .chip.disabled,
.nusa-calendar .chip-orange.disabled {
  background: rgba(255, 255, 255, 0.05);
}
.nusa-calendar .chip.disabled image { color: rgba(255, 255, 255, 0.28); }

.nusa-calendar .today { background: #ff4f45; border-radius: 999px; }
.nusa-calendar .selected-day { background: rgba(255, 255, 255, 0.16); border-radius: 999px; }
.nusa-calendar .day-cell { border-radius: 999px; }
.nusa-calendar .day-cell:hover { background: rgba(255, 255, 255, 0.10); }

.nusa-calendar .event { background: rgba(255, 255, 255, 0.09); border-radius: 7.5px; }
.nusa-calendar .event-blue { background: rgba(47, 140, 255, 0.16); border-radius: 7.5px; }
.nusa-calendar .bar-grey { background: rgba(255, 255, 255, 0.55); border-radius: 2.5px; }
.nusa-calendar .bar-blue { background: #2f8cff; border-radius: 2.5px; }

.nusa-calendar .del-chip { border-radius: 6px; }
.nusa-calendar .del-chip:hover { background: rgba(255, 255, 255, 0.16); }
.nusa-calendar .del-chip label { color: rgba(255, 255, 255, 0.62); }

.nusa-calendar .nav-btn { border-radius: 8px; }
.nusa-calendar .nav-btn:hover { background: rgba(255, 255, 255, 0.12); }

.nusa-calendar .timer-bar { padding-left: 16px; padding-right: 16px; }

.nusa-calendar entry {
  background: rgba(255, 255, 255, 0.08);
  color: #ffffff;
  caret-color: #ffffff;
  border: 1px solid rgba(255, 255, 255, 0.14);
  border-radius: 8px;
  box-shadow: none;
  outline: none;
  min-height: 0;
  padding: 0 8px;
  font-size: 13.75px;
}
.nusa-calendar entry:focus-within {
  border-color: rgba(255, 255, 255, 0.34);
  background: rgba(255, 255, 255, 0.11);
}
.nusa-calendar entry.entry-invalid {
  border-color: #ff4f45;
}
.nusa-calendar entry text {
  color: #ffffff;
  background: none;
}
.nusa-calendar entry placeholder {
  color: rgba(255, 255, 255, 0.45);
}

.nusa-calendar scrolledwindow,
.nusa-calendar scrolledwindow > viewport {
  background: none;
  border: none;
  box-shadow: none;
}
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

/// Nạp CSS `.nusa-calendar` đúng một lần cho mỗi `gdk::Display` ở mức `PRIORITY_USER + 1`.
pub(super) fn ensure_css(widget: &impl IsA<gtk::Widget>) {
    let display = WidgetExt::display(widget);
    let already = INSTALLED_DISPLAYS.with(|list| {
        let mut guard = list.borrow_mut();
        guard.retain(|w| w.upgrade().is_some());
        if guard.iter().any(|w| w.upgrade().as_ref() == Some(&display)) {
            return true;
        }
        guard.push(display.downgrade());
        false
    });
    if already {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, CSS_PRIORITY);
}

pub(super) fn build_view(calendar: &Calendar, view: View) -> Option<gtk::Widget> {
    match view {
        View::Calendar => Some(calendar::build(calendar)),
        _ => None,
    }
}

pub(super) fn build_home_slot(calendar: &Calendar, slot: HomeSlot) -> Option<gtk::Widget> {
    match slot {
        HomeSlot::Timer => Some(timer_slot::build(calendar)),
        HomeSlot::Week => Some(week_slot::build(calendar)),
        _ => None,
    }
}

pub(super) fn build_collapsed_bar(calendar: &Calendar) -> gtk::Widget {
    collapsed::build(calendar)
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
        const NAME: &'static str = "NusaCalendarCanvas";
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
    /// Widget vẽ trực tiếp bằng GSK cho thước hẹn giờ Pomodoro.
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
    widget: &impl IsA<gtk::Widget>,
    x: f64,
    center_y: f64,
    w: f64,
    line_h: f64,
) {
    place(fixed, widget, x, center_y - line_h / 2.0, Some(w), Some(line_h));
}

pub(super) fn place_center(
    fixed: &gtk::Fixed,
    widget: &impl IsA<gtk::Widget>,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
) {
    place(fixed, widget, cx - w / 2.0, cy - h / 2.0, Some(w), Some(h));
}

pub(super) fn rgba(r: f32, g: f32, b: f32, a: f32) -> gdk::RGBA {
    gdk::RGBA::new(r, g, b, a)
}

pub(super) fn grect(x: f64, y: f64, w: f64, h: f64) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, w as f32, h as f32)
}

pub(super) fn rounded_rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> gsk::RoundedRect {
    gsk::RoundedRect::from_rect(grect(x, y, w, h), r as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_strictly_scoped_under_nusa_calendar_and_avoids_button_rules() {
        let mut inside_rule = false;
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if !inside_rule && line.contains('{') {
                let selector_part = line.split('{').next().unwrap_or("");
                for sel in selector_part.split(',') {
                    let trimmed = sel.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    assert!(
                        trimmed.starts_with(".nusa-calendar"),
                        "selector không cô lập dưới .nusa-calendar: {trimmed}"
                    );
                    assert!(
                        !trimmed.contains("button"),
                        "không được dùng rule cho gtk::Button: {trimmed}"
                    );
                }
                if !line.contains('}') {
                    inside_rule = true;
                }
            } else if inside_rule && line.contains('}') {
                inside_rule = false;
            }
        }
    }
}
