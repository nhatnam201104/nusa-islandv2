//! Màn `View::Calendar` (`625 × 310 px` @ 1,25×, Mốc 6a):
//! - Cột trái: tiêu đề thứ + ngày + `TUẦN {week}`, chip đỏ `"+ Thêm sự kiện"` mở/đóng form gọn
//!   (`gtk::Entry` chỉ `set_can_focus`/`grab_focus` khi `visible && calendar_active`), danh sách cuộn sự kiện
//!   ngày đang chọn (sự kiện cục bộ có chip `×` xoá dùng `PropagationPhase::Capture` + `Claimed`).
//! - Cột phải: điều hướng `‹` `THÁNG m/yyyy` `›` và lưới 7 cột `T2..CN` lịch thật, chấm tròn sự kiện,
//!   vòng tròn đỏ hôm nay, chọn ngày đổi lọc cột trái.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;

use super::super::state::{
    CalendarDate, CalendarEventItem, WEEKDAYS_SHORT, build_local_event_timestamps, month_grid,
};
use super::super::{Calendar, CalendarLifecycle, CalendarViewSnapshot};
use super::{CSS_ROOT, ensure_css, make_box, make_label, place, place_center, place_text};
use crate::metrics::{View, pt, pt_i32};

const LEFT_X: f64 = pt(25.5);
const LEFT_W: f64 = pt(214.5);
const GRID_X: [f64; 7] = [
    pt(272.0),
    pt(303.5),
    pt(335.0),
    pt(365.0),
    pt(395.5),
    pt(427.0),
    pt(458.0),
];
const GRID_HEADER_Y: f64 = pt(72.5);
const GRID_FIRST_ROW_Y: f64 = pt(94.5);
const GRID_ROW_STEP: f64 = pt(24.0);

const LIST_Y_CLOSED: f64 = pt(88.0);
const LIST_H_CLOSED: f64 = pt(136.0);
const LIST_Y_FORM_OPEN: f64 = pt(148.0);
const LIST_H_FORM_OPEN: f64 = pt(76.0);

fn should_entries_accept_focus(lc: CalendarLifecycle, form_open: bool) -> bool {
    lc.visible && lc.calendar_active && form_open
}

pub(super) fn build(calendar: &Calendar) -> gtk::Widget {
    let size = View::Calendar.size();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    // ----- CỘT TRÁI: tiêu đề ngày chọn, chip "+ Thêm sự kiện", form gọn, danh sách sự kiện -----
    let head_box = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(5.0));
    let head_wd = make_label("", &["t12", "w8", "red"], 0.0, false);
    let head_day = make_label("", &["t12", "w8"], 0.0, false);
    let head_week = make_label("", &["t12", "w7", "red-soft"], 0.0, false);
    head_box.append(&head_wd);
    head_box.append(&head_day);
    head_box.append(&head_week);
    place_text(&fixed, &head_box, LEFT_X, pt(48.5), pt(175.0), pt(16.0));

    let subtitle_lbl = make_label("", &["t12", "w5", "dim"], 0.0, true);
    place_text(&fixed, &subtitle_lbl, LEFT_X, pt(71.0), pt(120.0), pt(16.0));

    let add_chip = make_box(&["chip-red"]);
    add_chip.set_cursor_from_name(Some("pointer"));
    let add_chip_lbl = make_label("+ Thêm sự kiện", &["t11", "w6", "red"], 0.5, false);
    add_chip_lbl.set_hexpand(true);
    add_chip_lbl.set_vexpand(true);
    add_chip.append(&add_chip_lbl);
    place(&fixed, &add_chip, pt(152.0), pt(61.0), Some(pt(88.0)), Some(pt(20.0)));

    // Form nhập sự kiện cục bộ gọn.
    let form_box = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(6.0));
    form_box.set_visible(false);

    let title_entry = gtk::Entry::new();
    title_entry.set_placeholder_text(Some("Tên sự kiện…"));
    title_entry.set_size_request(LEFT_W.round() as i32, pt_i32(24.0));
    title_entry.set_can_focus(false);
    form_box.append(&title_entry);

    let form_row = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(6.0));
    let time_entry = gtk::Entry::new();
    time_entry.set_placeholder_text(Some("HH:MM"));
    time_entry.set_text("09:00");
    time_entry.set_size_request(pt_i32(68.0), pt_i32(22.0));
    time_entry.set_can_focus(false);
    form_row.append(&time_entry);

    let all_day_flag = Rc::new(Cell::new(false));
    let all_day_chip = make_box(&["chip"]);
    all_day_chip.set_cursor_from_name(Some("pointer"));
    all_day_chip.set_size_request(pt_i32(66.0), pt_i32(22.0));
    let all_day_lbl = make_label("Cả ngày", &["t11", "w6", "dim"], 0.5, false);
    all_day_lbl.set_hexpand(true);
    all_day_lbl.set_vexpand(true);
    all_day_chip.append(&all_day_lbl);
    form_row.append(&all_day_chip);

    let save_chip = make_box(&["chip-red"]);
    save_chip.set_cursor_from_name(Some("pointer"));
    save_chip.set_hexpand(true);
    save_chip.set_size_request(pt_i32(68.0), pt_i32(22.0));
    let save_lbl = make_label("Lưu", &["t11", "w6", "red"], 0.5, false);
    save_lbl.set_hexpand(true);
    save_lbl.set_vexpand(true);
    save_chip.append(&save_lbl);
    form_row.append(&save_chip);

    form_box.append(&form_row);
    place(&fixed, &form_box, LEFT_X, pt(88.0), Some(LEFT_W), Some(pt(54.0)));

    // Danh sách sự kiện cuộn dọc.
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(6.0));
    list_box.set_valign(gtk::Align::Start);
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .kinetic_scrolling(false)
        .child(&list_box)
        .build();
    place(
        &fixed,
        &scrolled,
        LEFT_X,
        LIST_Y_CLOSED,
        Some(LEFT_W),
        Some(LIST_H_CLOSED),
    );

    let form_open = Rc::new(Cell::new(false));
    let sync_focus = {
        let title_entry = title_entry.clone();
        let time_entry = time_entry.clone();
        let all_day_flag = Rc::clone(&all_day_flag);
        move |lc: CalendarLifecycle, is_open: bool| {
            let allow = should_entries_accept_focus(lc, is_open);
            if !allow {
                clear_entry_focus(&title_entry);
                clear_entry_focus(&time_entry);
                title_entry.set_can_focus(false);
                time_entry.set_can_focus(false);
            } else {
                title_entry.set_can_focus(true);
                time_entry.set_can_focus(!all_day_flag.get());
            }
        }
    };

    let set_form_open = {
        let fixed = fixed.clone();
        let form_box = form_box.clone();
        let scrolled = scrolled.clone();
        let add_chip_lbl = add_chip_lbl.clone();
        let title_entry = title_entry.clone();
        let time_entry = time_entry.clone();
        let form_open = Rc::clone(&form_open);
        let sync_focus = sync_focus.clone();
        let cal = calendar.clone();
        move |open: bool, focus_title: bool| {
            form_open.set(open);
            form_box.set_visible(open);
            add_chip_lbl.set_text(if open { "Huỷ" } else { "+ Thêm sự kiện" });
            title_entry.remove_css_class("entry-invalid");
            time_entry.remove_css_class("entry-invalid");
            if open {
                scrolled.set_size_request(LEFT_W.round() as i32, LIST_H_FORM_OPEN.round() as i32);
                fixed.move_(&scrolled, LEFT_X, LIST_Y_FORM_OPEN);
            } else {
                scrolled.set_size_request(LEFT_W.round() as i32, LIST_H_CLOSED.round() as i32);
                fixed.move_(&scrolled, LEFT_X, LIST_Y_CLOSED);
            }
            let lc = cal.lifecycle();
            sync_focus(lc, open);
            if open && focus_title && should_entries_accept_focus(lc, true) {
                title_entry.grab_focus();
            }
        }
    };

    // Toggle form "+ Thêm sự kiện"
    {
        let form_open = Rc::clone(&form_open);
        let set_form_open = set_form_open.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let next = !form_open.get();
            set_form_open(next, next);
        });
        add_chip.add_controller(click);
    }

    // Toggle "Cả ngày"
    {
        let all_day_flag = Rc::clone(&all_day_flag);
        let all_day_chip_cb = all_day_chip.clone();
        let all_day_lbl = all_day_lbl.clone();
        let time_entry = time_entry.clone();
        let form_open = Rc::clone(&form_open);
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let next = !all_day_flag.get();
            all_day_flag.set(next);
            if next {
                all_day_chip_cb.remove_css_class("chip");
                all_day_chip_cb.add_css_class("chip-orange");
                all_day_lbl.remove_css_class("dim");
                all_day_lbl.add_css_class("orange");
                time_entry.set_sensitive(false);
                clear_entry_focus(&time_entry);
                time_entry.set_can_focus(false);
                time_entry.remove_css_class("entry-invalid");
            } else {
                all_day_chip_cb.remove_css_class("chip-orange");
                all_day_chip_cb.add_css_class("chip");
                all_day_lbl.remove_css_class("orange");
                all_day_lbl.add_css_class("dim");
                time_entry.set_sensitive(true);
                time_entry.set_can_focus(should_entries_accept_focus(cal.lifecycle(), form_open.get()));
            }
        });
        all_day_chip.add_controller(click);
    }

    // Submit form ("Lưu" hoặc phím Enter trong Entry)
    let submit_form = {
        let title_entry = title_entry.clone();
        let time_entry = time_entry.clone();
        let all_day_flag = Rc::clone(&all_day_flag);
        let cal = calendar.clone();
        let set_form_open = set_form_open.clone();
        move || {
            let raw_title = title_entry.text().to_string();
            let trimmed = raw_title.trim();
            if trimmed.is_empty() || trimmed.chars().count() > super::super::protocol::MAX_EVENT_TITLE_CHARS {
                title_entry.add_css_class("entry-invalid");
                return;
            }
            title_entry.remove_css_class("entry-invalid");

            let all_day = all_day_flag.get();
            let selected = cal.calendar_snapshot().selected_date;
            let time_text = time_entry.text().to_string();
            let Some((start_ts, end_ts)) = build_local_event_timestamps(selected, &time_text, all_day) else {
                time_entry.add_css_class("entry-invalid");
                return;
            };
            time_entry.remove_css_class("entry-invalid");

            cal.add_local_event(trimmed.to_owned(), start_ts, end_ts, all_day);
            title_entry.set_text("");
            set_form_open(false, false);
        }
    };

    {
        let submit = submit_form.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            submit();
        });
        save_chip.add_controller(click);
    }
    {
        let submit = submit_form.clone();
        title_entry.connect_activate(move |_| submit());
    }
    {
        let submit = submit_form;
        time_entry.connect_activate(move |_| submit());
    }

    // Đồng bộ focus theo lifecycle visible & calendar_active
    sync_focus(calendar.lifecycle(), false);
    {
        let fixed_weak = fixed.downgrade();
        let form_open = Rc::clone(&form_open);
        let sync_focus = sync_focus.clone();
        calendar.on_lifecycle_change(move |lc| {
            if fixed_weak.upgrade().is_none() {
                return;
            }
            sync_focus(lc, form_open.get());
        });
    }

    // ----- CỘT PHẢI: điều hướng ‹ THÁNG m/yyyy › + lưới 7 cột T2..CN -----
    let prev_btn = make_box(&["nav-btn"]);
    prev_btn.set_cursor_from_name(Some("pointer"));
    let prev_lbl = make_label("‹", &["t15", "w7", "red"], 0.5, false);
    prev_lbl.set_hexpand(true);
    prev_lbl.set_vexpand(true);
    prev_btn.append(&prev_lbl);
    place_center(&fixed, &prev_btn, pt(276.0), pt(48.5), pt(24.0), pt(22.0));
    {
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            cal.navigate_month(-1);
        });
        prev_btn.add_controller(click);
    }

    let month_title = make_label("", &["t12", "w8", "red"], 0.5, false);
    place_text(&fixed, &month_title, pt(292.0), pt(48.5), pt(154.0), pt(18.0));

    let next_btn = make_box(&["nav-btn"]);
    next_btn.set_cursor_from_name(Some("pointer"));
    let next_lbl = make_label("›", &["t15", "w7", "red"], 0.5, false);
    next_lbl.set_hexpand(true);
    next_lbl.set_vexpand(true);
    next_btn.append(&next_lbl);
    place_center(&fixed, &next_btn, pt(458.0), pt(48.5), pt(24.0), pt(22.0));
    {
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            cal.navigate_month(1);
        });
        next_btn.add_controller(click);
    }

    for (col, (&name, &x)) in WEEKDAYS_SHORT.iter().zip(GRID_X.iter()).enumerate() {
        let cls: &[&str] = if col >= 5 {
            &["t11", "w6", "faint"]
        } else {
            &["t11", "w6"]
        };
        let lbl = make_label(name, cls, 0.5, false);
        place_center(&fixed, &lbl, x, GRID_HEADER_Y, pt(26.0), pt(14.0));
    }

    const GRID_BOX_X: f64 = pt(256.0);
    const GRID_BOX_Y: f64 = pt(82.0);
    let grid_container = gtk::Fixed::new();
    place(
        &fixed,
        &grid_container,
        GRID_BOX_X,
        GRID_BOX_Y,
        Some(size.width - GRID_BOX_X),
        Some(size.height - GRID_BOX_Y),
    );
    let day_cells: Rc<RefCell<Vec<DayCell>>> = Rc::new(RefCell::new(Vec::with_capacity(42)));
    for r in 0..6usize {
        let y = GRID_FIRST_ROW_Y + (r as f64) * GRID_ROW_STEP - GRID_BOX_Y;
        for (col, &x) in GRID_X.iter().enumerate() {
            let cell = DayCell::new(calendar, col >= 5);
            place_center(&grid_container, &cell.root, x - GRID_BOX_X, y, pt(24.0), pt(22.0));
            day_cells.borrow_mut().push(cell);
        }
    }

    let render = {
        let head_wd = head_wd.clone();
        let head_day = head_day.clone();
        let head_week = head_week.clone();
        let subtitle_lbl = subtitle_lbl.clone();
        let list_box = list_box.clone();
        let month_title = month_title.clone();
        let day_cells = Rc::clone(&day_cells);
        let cal = calendar.clone();
        move |snap: &CalendarViewSnapshot| {
            let sel = snap.selected_date;
            head_wd.set_text(WEEKDAYS_SHORT[sel.weekday_mon0()]);
            head_day.set_text(&sel.day.to_string());
            head_week.set_text(&format!("TUẦN {}", sel.iso_week()));

            let ev_count = snap.selected_events.len();
            if ev_count == 0 {
                subtitle_lbl.set_text(if sel == snap.today {
                    "Hôm nay trống lịch"
                } else {
                    "Ngày trống lịch"
                });
            } else {
                subtitle_lbl.set_text(&format!("{ev_count} sự kiện"));
            }

            month_title.set_text(&format!("THÁNG {}/{}", snap.viewed_month, snap.viewed_year));

            render_event_list(&list_box, &snap.selected_events, &cal);

            let weeks = month_grid(snap.viewed_year, snap.viewed_month);
            let cells = day_cells.borrow();
            for (r, row_cells) in cells.as_chunks::<7>().0.iter().enumerate() {
                let week = weeks.get(r).copied().unwrap_or([0; 7]);
                for (col, cell) in row_cells.iter().enumerate() {
                    let day = week[col];
                    if day == 0 {
                        cell.clear();
                    } else {
                        let date = CalendarDate::from_ymd(snap.viewed_year, snap.viewed_month, day);
                        let is_today = date == Some(snap.today);
                        let is_selected = date == Some(snap.selected_date);
                        let has_dot = snap.month_event_days.contains(&day);
                        cell.set_day(date, is_today, is_selected, has_dot);
                    }
                }
            }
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

struct DayCell {
    root: gtk::Fixed,
    pill: gtk::Box,
    num: gtk::Label,
    dot: gtk::Box,
    date: Rc<Cell<Option<CalendarDate>>>,
    is_weekend: bool,
}

impl DayCell {
    fn new(calendar: &Calendar, is_weekend: bool) -> Self {
        let root = gtk::Fixed::new();
        root.set_size_request(pt_i32(24.0), pt_i32(22.0));

        let pill = make_box(&["day-cell"]);
        pill.set_can_target(false);
        place_center(&root, &pill, pt(12.0), pt(11.0), pt(21.0), pt(21.0));

        let num = make_label("", &["t13", "w6"], 0.5, false);
        num.set_can_target(false);
        place_center(&root, &num, pt(12.0), pt(10.5), pt(22.0), pt(18.0));

        let dot = make_box(&["bar-grey"]);
        dot.set_can_target(false);
        dot.set_visible(false);
        place_center(&root, &dot, pt(12.0), pt(20.0), pt(3.0), pt(3.0));

        let date_cell = Rc::new(Cell::new(None::<CalendarDate>));
        let click_date = Rc::clone(&date_cell);
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            if let Some(d) = click_date.get() {
                g.set_state(gtk::EventSequenceState::Claimed);
                cal.select_date(d);
            }
        });
        root.add_controller(click);

        Self {
            root,
            pill,
            num,
            dot,
            date: date_cell,
            is_weekend,
        }
    }

    fn clear(&self) {
        self.date.set(None);
        self.root.set_visible(false);
        self.root.set_cursor_from_name(None);
    }

    fn set_day(
        &self,
        date: Option<CalendarDate>,
        is_today: bool,
        is_selected: bool,
        has_dot: bool,
    ) {
        let Some(d) = date else {
            self.clear();
            return;
        };
        self.date.set(Some(d));
        self.root.set_visible(true);
        self.root.set_cursor_from_name(Some("pointer"));
        self.num.set_text(&d.day.to_string());

        self.pill.remove_css_class("today");
        self.pill.remove_css_class("selected-day");
        self.num.remove_css_class("faint");
        self.num.remove_css_class("w7");
        self.num.remove_css_class("w6");

        if is_today {
            self.pill.add_css_class("today");
            self.num.add_css_class("w7");
        } else if is_selected {
            self.pill.add_css_class("selected-day");
            self.num.add_css_class("w7");
        } else {
            self.num.add_css_class("w6");
            if self.is_weekend {
                self.num.add_css_class("faint");
            }
        }

        self.dot.set_visible(has_dot && !is_today);
    }
}

fn render_event_list(
    list_box: &gtk::Box,
    events: &[CalendarEventItem],
    calendar: &Calendar,
) {
    while let Some(child) = list_box.first_child() {
        list_box.remove(&child);
    }
    if events.is_empty() {
        return;
    }
    for item in events {
        list_box.append(&build_event_row(item, calendar));
    }
}

fn build_event_row(item: &CalendarEventItem, calendar: &Calendar) -> gtk::Box {
    let blue = item.all_day || item.is_eds();
    let card = make_box(&[if blue { "event-blue" } else { "event" }]);
    card.set_valign(gtk::Align::Start);
    card.set_spacing(pt_i32(6.0));
    card.set_size_request(-1, pt_i32(36.0));

    let bar = make_box(&[if blue { "bar-blue" } else { "bar-grey" }]);
    bar.set_size_request(pt_i32(3.0), pt_i32(25.0));
    bar.set_margin_start(pt_i32(5.0));
    bar.set_valign(gtk::Align::Center);
    card.append(&bar);

    let text_col = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(1.0));
    text_col.set_valign(gtk::Align::Center);
    text_col.set_hexpand(true);

    let title_cls: &[&str] = if blue {
        &["t13", "w7", "blue"]
    } else {
        &["t13", "w7"]
    };
    let title = make_label(&item.title, title_cls, 0.0, true);
    let detail_cls: &[&str] = if blue {
        &["t11", "w5", "blue"]
    } else {
        &["t11", "w5", "dim"]
    };
    let detail = make_label(&item.format_detail(), detail_cls, 0.0, true);
    text_col.append(&title);
    text_col.append(&detail);
    card.append(&text_col);

    if let Some(local_id) = item.local_id() {
        let del_chip = make_box(&["del-chip"]);
        del_chip.set_size_request(pt_i32(20.0), pt_i32(20.0));
        del_chip.set_valign(gtk::Align::Center);
        del_chip.set_margin_end(pt_i32(4.0));
        del_chip.set_cursor_from_name(Some("pointer"));
        let del_lbl = make_label("×", &["t13", "w6"], 0.5, false);
        del_lbl.set_hexpand(true);
        del_lbl.set_vexpand(true);
        del_chip.append(&del_lbl);

        // Capture + Claimed để không xung đột gesture nào bên dưới.
        let gesture = gtk::GestureClick::new();
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        gesture.connect_pressed(|g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
        });
        let cal = calendar.clone();
        gesture.connect_released(move |_, _, _, _| {
            cal.delete_local_event(local_id);
        });
        del_chip.add_controller(gesture);
        card.append(&del_chip);
    } else {
        text_col.set_margin_end(pt_i32(8.0));
    }

    card
}

fn clear_entry_focus(entry: &gtk::Entry) {
    if let Some(root) = entry.root()
        && let Some(focused) = root.focus()
        && (focused == *entry || focused.is_ancestor(entry))
    {
        root.set_focus(gtk::Widget::NONE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_view_geometry_stays_clear_of_bottom_rounded_corners() {
        let size = View::Calendar.size();
        assert_eq!(size.width, 625.0);
        assert_eq!(size.height, 310.0);
        assert!(LIST_Y_CLOSED + LIST_H_CLOSED <= size.height - crate::metrics::EXPANDED_RADIUS);
        assert!(LIST_Y_FORM_OPEN + LIST_H_FORM_OPEN <= size.height - crate::metrics::EXPANDED_RADIUS);
        assert!(GRID_FIRST_ROW_Y + 5.0 * GRID_ROW_STEP <= size.height - crate::metrics::EXPANDED_RADIUS);
    }

    #[test]
    fn entry_focus_guard_requires_visible_active_and_open_form() {
        let base = CalendarLifecycle {
            visible: true,
            calendar_active: true,
            ..CalendarLifecycle::default()
        };
        assert!(should_entries_accept_focus(base, true));
        assert!(!should_entries_accept_focus(base, false));
        assert!(!should_entries_accept_focus(
            CalendarLifecycle {
                visible: false,
                ..base
            },
            true
        ));
        assert!(!should_entries_accept_focus(
            CalendarLifecycle {
                calendar_active: false,
                ..base
            },
            true
        ));
    }
}
