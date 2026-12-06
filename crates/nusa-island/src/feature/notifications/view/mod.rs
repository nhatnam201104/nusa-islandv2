//! Tầng giao diện GTK4 cho feature `notifications` (`View::Notifications`, `625 × 248 px` @ 1,25×
//! và banner thu gọn `390 × 43 px`).
//!
//! Tuân thủ quy tắc kiến trúc:
//! - Không dùng `gtk::Button` (dùng `gtk::Box` + `gtk::GestureClick`).
//! - CSS cô lập hoàn toàn dưới `.nusa-notifications`, nạp tối đa một lần cho mỗi `gdk::Display`
//!   ở `STYLE_PROVIDER_PRIORITY_USER + 1`, bỏ nền `scrolledwindow > viewport`.
//! - Chip `×` dùng `PropagationPhase::Capture` + `Claimed` để không kích hoạt click mở thông báo.
//! - 0 timer, 0 tick callback khi nhàn rỗi.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib, pango};

use super::protocol::{NotificationItem, NotificationUrgency};
use super::{Notifications, NotificationsBannerSnapshot, NotificationsViewSnapshot};
use crate::metrics::{View, pt, pt_i32};

pub(super) const CSS_ROOT: &str = "nusa-notifications";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;
const FALLBACK_ICON: &str = "preferences-system-notifications-symbolic";

const HEADER_X: f64 = pt(14.0);
const HEADER_Y: f64 = pt(10.0);
const HEADER_W: f64 = pt(472.0);
const HEADER_H: f64 = pt(22.0);
const CLEAR_W: f64 = pt(64.0);

const LIST_X: f64 = pt(14.0);
const LIST_Y: f64 = pt(38.0);
const LIST_W: f64 = pt(472.0);
const LIST_H: f64 = pt(136.0);

const ROW_SPACING: i32 = pt_i32(4.0);
const ICON_PX: i32 = pt_i32(20.0);
const COLLAPSED_ICON_PX: i32 = pt_i32(15.0);
const DEL_CHIP_PX: i32 = pt_i32(18.0);

const CSS: &str = r#"
.nusa-notifications, .nusa-notifications label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-notifications image {
  color: rgba(255, 255, 255, 0.88);
  -gtk-icon-shadow: none;
}
.nusa-notifications .notif-title {
  font-size: 13.75px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.88);
}
.nusa-notifications .count-badge {
  background: rgba(255, 255, 255, 0.14);
  border-radius: 999px;
  padding: 0 7px;
}
.nusa-notifications .count-badge label {
  font-size: 11.25px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.92);
}
.nusa-notifications .dnd-chip,
.nusa-notifications .clear-chip {
  background: rgba(255, 255, 255, 0.10);
  border-radius: 10px;
  padding: 0 10px;
}
.nusa-notifications .dnd-chip:hover,
.nusa-notifications .clear-chip:hover {
  background: rgba(255, 255, 255, 0.18);
}
.nusa-notifications .dnd-chip.active {
  background: rgba(255, 159, 28, 0.28);
  border: 1px solid rgba(255, 159, 28, 0.55);
}
.nusa-notifications .dnd-chip.active label {
  color: #ffcf70;
}
.nusa-notifications .dnd-chip label,
.nusa-notifications .clear-chip label {
  font-size: 12.5px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.92);
}
.nusa-notifications .clear-chip.disabled {
  background: rgba(255, 255, 255, 0.04);
}
.nusa-notifications .clear-chip.disabled label {
  color: rgba(255, 255, 255, 0.30);
}
.nusa-notifications scrolledwindow,
.nusa-notifications scrolledwindow > viewport {
  background: none;
  border: none;
  box-shadow: none;
}
.nusa-notifications .notif-row {
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.07);
  border-radius: 11px;
  padding: 7px 10px;
}
.nusa-notifications .notif-row:hover {
  background: rgba(255, 255, 255, 0.12);
}
.nusa-notifications .notif-row.critical {
  border-left: 3px solid rgba(255, 79, 69, 0.92);
}
.nusa-notifications .notif-meta {
  font-size: 11.25px;
  font-weight: 500;
  color: rgba(255, 255, 255, 0.52);
}
.nusa-notifications .notif-row-title {
  font-size: 13.75px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.95);
}
.nusa-notifications .notif-row-body {
  font-size: 12.5px;
  font-weight: 400;
  color: rgba(255, 255, 255, 0.68);
}
.nusa-notifications .notif-del-chip {
  border-radius: 8px;
}
.nusa-notifications .notif-del-chip:hover {
  background: rgba(255, 79, 69, 0.25);
}
.nusa-notifications .notif-del-chip label {
  font-size: 15px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.65);
}
.nusa-notifications .empty-label {
  font-size: 15px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.48);
}
.nusa-notifications.notif-collapsed-bar {
  padding-left: 15px;
  padding-right: 15px;
}
.nusa-notifications .collapsed-title {
  font-size: 13.75px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.95);
}
.nusa-notifications .collapsed-body {
  font-size: 12.5px;
  font-weight: 400;
  color: rgba(255, 255, 255, 0.65);
}
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

fn ensure_css(widget: &impl IsA<gtk::Widget>) {
    let display = WidgetExt::display(widget);
    let already = INSTALLED_DISPLAYS.with(|list| {
        let mut guard = list.borrow_mut();
        guard.retain(|w| w.upgrade().is_some());
        if guard.iter().any(|w| w.upgrade().as_ref() == Some(&display)) {
            return true;
        }
        let weak = glib::WeakRef::new();
        weak.set(Some(&display));
        guard.push(weak);
        false
    });
    if already {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, CSS_PRIORITY);
}

pub(super) fn format_time_hhmm(timestamp_ms: i64) -> String {
    if timestamp_ms <= 0 {
        return String::new();
    }
    let secs = timestamp_ms.div_euclid(1000);
    glib::DateTime::from_unix_local(secs)
        .ok()
        .and_then(|dt| dt.format("%H:%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

pub(super) fn format_meta_line(app_name: &str, timestamp_ms: i64) -> String {
    let time = format_time_hhmm(timestamp_ms);
    match (app_name.is_empty(), time.is_empty()) {
        (true, true) => "Hệ thống".to_owned(),
        (false, true) => app_name.to_owned(),
        (true, false) => time,
        (false, false) => format!("{app_name} · {time}"),
    }
}

fn resolve_icon_name(widget: &impl IsA<gtk::Widget>, icon: Option<&str>) -> String {
    if let Some(name) = icon.filter(|s| !s.is_empty()) {
        let theme = gtk::IconTheme::for_display(&WidgetExt::display(widget));
        if theme.has_icon(name) {
            return name.to_owned();
        }
    }
    FALLBACK_ICON.to_owned()
}

/// Dựng giao diện `View::Notifications` (`625 × 248 px`) cho feature `notifications`.
pub(in crate::feature::notifications) fn build_view(notif: &Notifications) -> gtk::Widget {
    let size = View::Notifications.size();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width.round() as i32, size.height.round() as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(6.0));
    header.set_size_request(HEADER_W.round() as i32, HEADER_H.round() as i32);

    let title_lbl = gtk::Label::new(Some("Thông báo"));
    title_lbl.add_css_class("notif-title");
    title_lbl.set_valign(gtk::Align::Center);
    header.append(&title_lbl);

    let count_badge = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    count_badge.add_css_class("count-badge");
    count_badge.set_valign(gtk::Align::Center);
    let count_lbl = gtk::Label::new(None);
    count_badge.append(&count_lbl);
    header.append(&count_badge);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    header.append(&spacer);

    let dnd_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dnd_chip.add_css_class("dnd-chip");
    dnd_chip.set_size_request(-1, HEADER_H.round() as i32);
    dnd_chip.set_cursor_from_name(Some("pointer"));
    let dnd_lbl = gtk::Label::new(Some("Không làm phiền"));
    dnd_lbl.set_valign(gtk::Align::Center);
    dnd_chip.append(&dnd_lbl);
    let notif_dnd = notif.clone();
    let dnd_click = gtk::GestureClick::new();
    dnd_click.connect_released(move |_, _, _, _| {
        notif_dnd.toggle_dnd();
    });
    dnd_chip.add_controller(dnd_click);
    header.append(&dnd_chip);

    let clear_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    clear_chip.add_css_class("clear-chip");
    clear_chip.set_size_request(CLEAR_W.round() as i32, HEADER_H.round() as i32);
    let clear_lbl = gtk::Label::new(Some("Xoá hết"));
    clear_lbl.set_hexpand(true);
    clear_lbl.set_halign(gtk::Align::Center);
    clear_lbl.set_valign(gtk::Align::Center);
    clear_chip.append(&clear_lbl);

    let has_clearable_flag = Rc::new(Cell::new(false));
    let clear_flag = Rc::clone(&has_clearable_flag);
    let notif_clear = notif.clone();
    let clear_click = gtk::GestureClick::new();
    clear_click.connect_released(move |_, _, _, _| {
        if clear_flag.get() {
            notif_clear.clear_all();
        }
    });
    clear_chip.add_controller(clear_click);
    header.append(&clear_chip);

    fixed.put(&header, HEADER_X, HEADER_Y);

    let list_box = gtk::Box::new(gtk::Orientation::Vertical, ROW_SPACING);
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .kinetic_scrolling(false)
        .child(&list_box)
        .build();
    scrolled.set_size_request(LIST_W.round() as i32, LIST_H.round() as i32);
    fixed.put(&scrolled, LIST_X, LIST_Y);

    let render = {
        let list_box = list_box.clone();
        let count_badge = count_badge.clone();
        let count_lbl = count_lbl.clone();
        let dnd_chip = dnd_chip.clone();
        let clear_chip = clear_chip.clone();
        let has_clearable_flag = Rc::clone(&has_clearable_flag);
        let notif = notif.clone();
        move |snap: &NotificationsViewSnapshot| {
            let total = snap.items.len();
            if total > 0 {
                count_lbl.set_text(&total.to_string());
                count_badge.set_visible(true);
            } else {
                count_badge.set_visible(false);
            }

            if snap.dnd {
                dnd_chip.add_css_class("active");
            } else {
                dnd_chip.remove_css_class("active");
            }

            has_clearable_flag.set(snap.has_clearable);
            if snap.has_clearable {
                clear_chip.remove_css_class("disabled");
                clear_chip.set_cursor_from_name(Some("pointer"));
            } else {
                clear_chip.add_css_class("disabled");
                clear_chip.set_cursor_from_name(None);
            }

            while let Some(child) = list_box.first_child() {
                list_box.remove(&child);
            }

            if snap.items.is_empty() {
                let empty_box = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(6.0));
                empty_box.set_hexpand(true);
                empty_box.set_vexpand(true);
                empty_box.set_halign(gtk::Align::Center);
                empty_box.set_valign(gtk::Align::Center);
                empty_box.set_size_request(-1, LIST_H.round() as i32);

                let icon = gtk::Image::from_icon_name(FALLBACK_ICON);
                icon.set_pixel_size(ICON_PX);
                empty_box.append(&icon);

                let empty_lbl = gtk::Label::new(Some("Không có thông báo mới"));
                empty_lbl.add_css_class("empty-label");
                empty_box.append(&empty_lbl);

                list_box.append(&empty_box);
                return;
            }

            for item in &snap.items {
                list_box.append(&build_row(item, &notif));
            }
        }
    };

    render(&notif.view_snapshot());

    let fixed_weak = fixed.downgrade();
    notif.on_view_change(move |snap| {
        if fixed_weak.upgrade().is_none() {
            return;
        }
        render(snap);
    });

    fixed.upcast()
}

fn build_row(item: &NotificationItem, notif: &Notifications) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(8.0));
    row.add_css_class("notif-row");
    if item.urgency == NotificationUrgency::Critical {
        row.add_css_class("critical");
    }
    row.set_cursor_from_name(Some("pointer"));

    let icon = gtk::Image::new();
    icon.set_pixel_size(ICON_PX);
    icon.set_valign(gtk::Align::Center);
    icon.set_icon_name(Some(&resolve_icon_name(&row, item.icon.as_deref())));
    row.append(&icon);

    let text_col = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(1.0));
    text_col.set_hexpand(true);
    text_col.set_valign(gtk::Align::Center);

    let meta_lbl = gtk::Label::new(Some(&format_meta_line(&item.app_name, item.timestamp_ms)));
    meta_lbl.add_css_class("notif-meta");
    meta_lbl.set_xalign(0.0);
    meta_lbl.set_single_line_mode(true);
    meta_lbl.set_ellipsize(pango::EllipsizeMode::End);
    meta_lbl.set_width_chars(1);
    meta_lbl.set_max_width_chars(1);
    text_col.append(&meta_lbl);

    let title_text = if item.title.is_empty() {
        item.app_name.as_str()
    } else {
        item.title.as_str()
    };
    let title_lbl = gtk::Label::new(Some(title_text));
    title_lbl.add_css_class("notif-row-title");
    title_lbl.set_xalign(0.0);
    title_lbl.set_single_line_mode(true);
    title_lbl.set_ellipsize(pango::EllipsizeMode::End);
    title_lbl.set_width_chars(1);
    title_lbl.set_max_width_chars(1);
    text_col.append(&title_lbl);

    if !item.body.is_empty() {
        let body_lbl = gtk::Label::new(Some(&item.body));
        body_lbl.add_css_class("notif-row-body");
        body_lbl.set_xalign(0.0);
        body_lbl.set_single_line_mode(true);
        body_lbl.set_ellipsize(pango::EllipsizeMode::End);
        body_lbl.set_width_chars(1);
        body_lbl.set_max_width_chars(1);
        text_col.append(&body_lbl);
    }

    row.append(&text_col);

    // Chip `×`: Capture + Claimed để không kích hoạt click mở thông báo của hàng.
    let del_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    del_chip.add_css_class("notif-del-chip");
    del_chip.set_size_request(DEL_CHIP_PX, DEL_CHIP_PX);
    del_chip.set_hexpand(false);
    del_chip.set_halign(gtk::Align::End);
    del_chip.set_valign(gtk::Align::Center);
    del_chip.set_cursor_from_name(Some("pointer"));
    let del_lbl = gtk::Label::new(Some("×"));
    del_lbl.set_size_request(DEL_CHIP_PX, DEL_CHIP_PX);
    del_lbl.set_hexpand(false);
    del_lbl.set_xalign(0.5);
    del_lbl.set_yalign(0.5);
    del_chip.append(&del_lbl);

    let item_id = item.id;
    let del_gesture = gtk::GestureClick::new();
    del_gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    del_gesture.connect_pressed(|g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
    });
    let notif_del = notif.clone();
    del_gesture.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        notif_del.dismiss_item(item_id);
    });
    del_chip.add_controller(del_gesture);
    row.append(&del_chip);

    let row_click = gtk::GestureClick::new();
    let notif_act = notif.clone();
    row_click.connect_released(move |_, _, _, _| {
        notif_act.activate_item(item_id);
    });
    row.add_controller(row_click);

    row
}

/// Dựng banner thu gọn `390 × 43 px` cho thông báo mới đến.
pub(in crate::feature::notifications) fn build_collapsed(notif: &Notifications) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(8.0));
    root.add_css_class(CSS_ROOT);
    root.add_css_class("notif-collapsed-bar");
    root.set_overflow(gtk::Overflow::Hidden);
    ensure_css(&root);

    let icon = gtk::Image::from_icon_name(FALLBACK_ICON);
    icon.set_pixel_size(COLLAPSED_ICON_PX);
    icon.set_valign(gtk::Align::Center);

    let title_lbl = gtk::Label::new(None);
    title_lbl.add_css_class("collapsed-title");
    title_lbl.set_single_line_mode(true);
    title_lbl.set_ellipsize(pango::EllipsizeMode::End);
    title_lbl.set_valign(gtk::Align::Center);

    let body_lbl = gtk::Label::new(None);
    body_lbl.add_css_class("collapsed-body");
    body_lbl.set_single_line_mode(true);
    body_lbl.set_ellipsize(pango::EllipsizeMode::End);
    body_lbl.set_hexpand(true);
    body_lbl.set_xalign(0.0);
    body_lbl.set_valign(gtk::Align::Center);

    root.append(&icon);
    root.append(&title_lbl);
    root.append(&body_lbl);

    let apply_banner = {
        let root = root.clone();
        let icon = icon.clone();
        let title_lbl = title_lbl.clone();
        let body_lbl = body_lbl.clone();
        move |snap: &NotificationsBannerSnapshot| {
            let Some(ref item) = snap.item else {
                icon.set_icon_name(Some(FALLBACK_ICON));
                title_lbl.set_text("");
                body_lbl.set_text("");
                body_lbl.set_visible(false);
                return;
            };
            icon.set_icon_name(Some(&resolve_icon_name(&root, item.icon.as_deref())));
            let title_text = if item.title.is_empty() {
                item.app_name.as_str()
            } else {
                item.title.as_str()
            };
            title_lbl.set_text(title_text);
            if item.body.is_empty() {
                body_lbl.set_visible(false);
            } else {
                body_lbl.set_visible(true);
                body_lbl.set_text(&item.body);
            }
        }
    };

    apply_banner(&notif.banner_snapshot());

    let root_weak = root.downgrade();
    notif.on_banner_change(move |snap| {
        if root_weak.upgrade().is_none() {
            return;
        }
        apply_banner(snap);
    });

    root.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_strictly_scoped_under_nusa_notifications_and_avoids_button_rules() {
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() || !line.contains('{') {
                continue;
            }
            let selector_part = line.split('{').next().unwrap_or("");
            for sel in selector_part.split(',') {
                let trimmed = sel.trim();
                assert!(
                    trimmed.starts_with(".nusa-notifications"),
                    "selector không cô lập dưới .nusa-notifications: {trimmed}"
                );
                assert!(
                    !trimmed.contains("button"),
                    "không được dùng rule cho gtk::Button: {trimmed}"
                );
            }
        }
    }

    #[test]
    fn geometry_stays_clear_of_bottom_rounded_corners() {
        let size = View::Notifications.size();
        assert_eq!(size.width, 625.0);
        assert_eq!(size.height, 248.0);
        assert!(LIST_Y + LIST_H <= size.height - crate::metrics::EXPANDED_RADIUS);
    }

    #[test]
    fn meta_line_formats_app_and_time_cleanly() {
        assert_eq!(format_meta_line("", 0), "Hệ thống");
        assert_eq!(format_meta_line("Mail", 0), "Mail");
        let with_time = format_meta_line("Mail", 1_700_000_000_000);
        assert!(with_time.starts_with("Mail · "), "{with_time}");
    }
}
