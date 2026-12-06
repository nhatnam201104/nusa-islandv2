//! Ô `HomeSlot::Week` trên màn Home (`280 × 183 px` @ 1,25×, Mốc 6a).
//!
//! - Nhãn `T{tháng}` (`t22 w8`)
//! - Dải 6 ngày quanh hôm nay có chấm xanh cho ngày có sự kiện
//! - Phần dưới hiển thị tối đa 2 sự kiện hôm nay hoặc `"Hôm nay trống lịch"`
//! - Bấm vào ô mở màn `View::Calendar`.

use gtk::prelude::*;

use super::super::state::{WEEKDAYS_SHORT, week_strip};
use super::super::{Calendar, CalendarViewSnapshot};
use super::{CSS_ROOT, ensure_css, make_box, make_label, place, place_center, place_text};
use crate::feature::HomeSlot;
use crate::layout;
use crate::metrics::{pt, pt_i32};

const STRIP_START_CX: f64 = pt(69.0);
const STRIP_STEP_X: f64 = pt(28.0);

pub(super) fn build(calendar: &Calendar) -> gtk::Widget {
    let size = layout::home_slot_size(HomeSlot::Week);
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    fixed.set_cursor_from_name(Some("pointer"));
    ensure_css(&fixed);

    let month_lbl = make_label("", &["t22", "w8", "tight"], 0.0, false);
    month_lbl.set_can_target(false);
    place_text(&fixed, &month_lbl, pt(10.0), pt(44.0), pt(54.0), pt(28.0));

    let strip_box = gtk::Fixed::new();
    strip_box.set_can_target(false);
    place(&fixed, &strip_box, 0.0, 0.0, Some(size.width), Some(pt(72.0)));

    let agenda_box = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(4.0));
    agenda_box.set_can_target(false);
    place(
        &fixed,
        &agenda_box,
        pt(10.0),
        pt(74.0),
        Some(pt(204.0)),
        Some(pt(64.0)),
    );

    let cal_click = calendar.clone();
    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, _, _| {
        cal_click.select_calendar_view();
    });
    fixed.add_controller(click);

    let render = {
        let month_lbl = month_lbl.clone();
        let strip_box = strip_box.clone();
        let agenda_box = agenda_box.clone();
        move |snap: &CalendarViewSnapshot| {
            month_lbl.set_text(&format!("T{}", snap.today.month));
            render_strip(&strip_box, snap);
            render_agenda(&agenda_box, snap);
        }
    };

    render(&calendar.calendar_snapshot());

    let fixed_weak = fixed.downgrade();
    calendar.on_calendar_change(move |snap| {
        if fixed_weak.upgrade().is_none() {
            return;
        }
        render(snap);
    });

    fixed.upcast()
}

fn render_strip(container: &gtk::Fixed, snap: &CalendarViewSnapshot) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    let days = week_strip(snap.today);
    for (i, day) in days.into_iter().enumerate() {
        let cx = STRIP_START_CX + STRIP_STEP_X * (i as f64);
        let is_today = day == snap.today;
        let is_edge = i == 0 || i == 5;
        let wd = WEEKDAYS_SHORT[day.weekday_mon0()];

        let top_cls: &[&str] = if is_today {
            &["t9", "w7"]
        } else if is_edge {
            &["t9", "w6", "ghost"]
        } else {
            &["t9", "w6", "faint"]
        };
        let wd_lbl = make_label(wd, top_cls, 0.5, false);
        place_center(container, &wd_lbl, cx, pt(38.6), pt(26.0), pt(11.0));

        let num_cls: &[&str] = if is_today {
            &["t22", "w7", "blue"]
        } else if is_edge {
            &["t15", "w5", "ghost"]
        } else {
            &["t15", "w5", "dim"]
        };
        let num_lbl = make_label(&format!("{:02}", day.day), num_cls, 0.5, false);
        let num_cy = if is_today { pt(51.5) } else { pt(50.5) };
        place_center(container, &num_lbl, cx, num_cy, pt(30.0), pt(24.0));

        if snap.week_dots[i] {
            let dot = make_box(&["bar-blue"]);
            place_center(container, &dot, cx, pt(65.0), pt(3.5), pt(3.5));
        }
    }
}

fn render_agenda(container: &gtk::Box, snap: &CalendarViewSnapshot) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    if snap.today_events.is_empty() {
        let empty = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(4.0));
        empty.set_valign(gtk::Align::Center);
        empty.set_vexpand(true);
        let icon = gtk::Image::from_icon_name("x-office-calendar-symbolic");
        icon.set_pixel_size(pt_i32(13.0));
        icon.add_css_class("dim");
        let lbl = make_label("Hôm nay trống lịch", &["t12", "w5", "dim"], 0.5, false);
        empty.append(&icon);
        empty.append(&lbl);
        container.append(&empty);
        return;
    }

    for item in snap.today_events.iter().take(2) {
        let blue = item.all_day || item.is_eds();
        let card = make_box(&[if blue { "event-blue" } else { "event" }]);
        card.set_spacing(pt_i32(6.0));
        card.set_size_request(-1, pt_i32(28.0));

        let bar = make_box(&[if blue { "bar-blue" } else { "bar-grey" }]);
        bar.set_size_request(pt_i32(3.0), pt_i32(18.0));
        bar.set_margin_start(pt_i32(5.0));
        bar.set_valign(gtk::Align::Center);
        card.append(&bar);

        let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
        col.set_valign(gtk::Align::Center);
        col.set_hexpand(true);
        col.set_margin_end(pt_i32(6.0));

        let title_cls: &[&str] = if blue {
            &["t11", "w7", "blue"]
        } else {
            &["t11", "w7"]
        };
        let title = make_label(&item.title, title_cls, 0.0, true);
        let detail_cls: &[&str] = if blue {
            &["t9", "w5", "blue"]
        } else {
            &["t9", "w5", "dim"]
        };
        let detail = make_label(&item.format_detail(), detail_cls, 0.0, true);
        col.append(&title);
        col.append(&detail);
        card.append(&col);
        container.append(&card);
    }
}
