//! Thanh thu gọn của feature `calendar`: hiện thông báo ngắn khi hết giờ Pomodoro.

use gtk::prelude::*;

use super::super::{Calendar, TimerViewSnapshot};
use super::{CSS_ROOT, ensure_css, make_label};
use crate::metrics::pt_i32;

const ICON_SIZE: i32 = pt_i32(16.0);
const SPACING: i32 = pt_i32(8.0);

pub(super) fn build(calendar: &Calendar) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, SPACING);
    root.add_css_class(CSS_ROOT);
    root.add_css_class("timer-bar");
    root.set_overflow(gtk::Overflow::Hidden);
    ensure_css(&root);

    let icon = gtk::Image::from_icon_name("alarm-symbolic");
    icon.set_pixel_size(ICON_SIZE);
    icon.add_css_class("orange");
    icon.set_valign(gtk::Align::Center);

    let label = make_label("", &["t12", "w6"], 0.0, true);
    label.set_hexpand(true);
    label.set_valign(gtk::Align::Center);

    root.append(&icon);
    root.append(&label);

    let apply = |snap: &TimerViewSnapshot, lbl: &gtk::Label| {
        let text = snap.banner.as_deref().unwrap_or("Hết giờ!");
        lbl.set_text(text);
    };

    apply(&calendar.timer_snapshot(), &label);

    let lbl_weak = label.downgrade();
    calendar.on_timer_change(move |snap| {
        if let Some(lbl) = lbl_weak.upgrade() {
            apply(snap, &lbl);
        }
    });

    root.upcast()
}
