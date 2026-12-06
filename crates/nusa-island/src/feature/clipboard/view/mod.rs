//! Tầng giao diện GTK4 cho feature `clipboard` (`View::Files`, `625 × 225 px` @ 1,25×).
//!
//! Tuân thủ quy tắc kiến trúc:
//! - Không dùng `gtk::Button` (dùng `gtk::Box` + `gtk::GestureClick`).
//! - CSS cô lập hoàn toàn dưới `.nusa-clipboard`, nạp tối đa một lần cho mỗi `gdk::Display`
//!   ở `STYLE_PROVIDER_PRIORITY_USER + 1`.
//! - `NotifyView` chỉ cập nhật danh sách hàng trong `GtkScrolledWindow` và nút `"Xoá hết"`,
//!   tuyệt đối không tạo lại hay sửa `gtk::Entry`.
//! - 0 timer, 0 tick callback khi nhàn rỗi.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib, pango};

use super::db::ClipboardEntry;
use super::{Clipboard, ClipboardLifecycle, ClipboardViewSnapshot};
use crate::metrics::{View, pt, pt_i32};

pub(super) const CSS_ROOT: &str = "nusa-clipboard";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

const TOOLBAR_Y: f64 = pt(24.0);
const ENTRY_X: f64 = pt(14.0);
const ENTRY_W: f64 = pt(400.0);
const TOOLBAR_H: f64 = pt(24.0);
const CLEAR_X: f64 = pt(422.0);
const CLEAR_W: f64 = pt(64.0);

const LIST_X: f64 = pt(14.0);
const LIST_Y: f64 = pt(56.0);
const LIST_W: f64 = pt(472.0);
const LIST_H: f64 = pt(100.0);

const ROW_H: i32 = pt_i32(30.0);
const ROW_SPACING: i32 = pt_i32(4.0);
const CHIP_W: i32 = pt_i32(26.0);
const CHIP_H: i32 = pt_i32(22.0);

const CSS: &str = r#"
.nusa-clipboard, .nusa-clipboard label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-clipboard entry {
  background: rgba(255, 255, 255, 0.08);
  color: #ffffff;
  caret-color: #ffffff;
  border: 1px solid rgba(255, 255, 255, 0.14);
  border-radius: 10px;
  box-shadow: none;
  outline: none;
  min-height: 0;
  padding: 0 10px;
  font-size: 13.75px;
}
.nusa-clipboard entry:focus-within {
  border-color: rgba(255, 255, 255, 0.34);
  background: rgba(255, 255, 255, 0.11);
}
.nusa-clipboard entry text {
  color: #ffffff;
  background: none;
}
.nusa-clipboard entry placeholder {
  color: rgba(255, 255, 255, 0.45);
}
.nusa-clipboard .clear-chip {
  background: rgba(255, 255, 255, 0.10);
  border-radius: 10px;
}
.nusa-clipboard .clear-chip:hover {
  background: rgba(255, 255, 255, 0.18);
}
.nusa-clipboard .clear-chip label {
  font-size: 13.75px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.92);
}
.nusa-clipboard .clear-chip.disabled {
  background: rgba(255, 255, 255, 0.04);
}
.nusa-clipboard .clear-chip.disabled label {
  color: rgba(255, 255, 255, 0.30);
}
.nusa-clipboard scrolledwindow,
.nusa-clipboard scrolledwindow > viewport {
  background: none;
  border: none;
  box-shadow: none;
}
.nusa-clipboard .clip-row {
  background: rgba(255, 255, 255, 0.06);
  border-radius: 10px;
  padding-left: 12px;
  padding-right: 8px;
}
.nusa-clipboard .clip-row:hover {
  background: rgba(255, 255, 255, 0.12);
}
.nusa-clipboard .clip-preview {
  font-size: 15px;
  font-weight: 500;
  color: rgba(255, 255, 255, 0.94);
}
.nusa-clipboard .clip-chip {
  border-radius: 8px;
}
.nusa-clipboard .clip-chip:hover {
  background: rgba(255, 255, 255, 0.14);
}
.nusa-clipboard .clip-chip label {
  font-size: 16.25px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.52);
}
.nusa-clipboard .clip-chip.pinned label {
  color: #f2b84b;
}
.nusa-clipboard .empty-label {
  font-size: 15px;
  color: rgba(255, 255, 255, 0.45);
}
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

/// Nạp CSS `.nusa-clipboard` đúng một lần cho mỗi `gdk::Display` ở mức `PRIORITY_USER + 1`.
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

fn empty_state_message(query: &str) -> &'static str {
    if query.trim().is_empty() {
        "Chưa có mục clipboard nào"
    } else {
        "Không tìm thấy kết quả"
    }
}

fn pin_glyph(pinned: bool) -> &'static str {
    if pinned { "★" } else { "☆" }
}

fn should_entry_accept_focus(lc: ClipboardLifecycle) -> bool {
    lc.visible && lc.files_active
}

/// Dựng giao diện `View::Files` (`625 × 225 px`) cho feature `clipboard`.
pub(in crate::feature::clipboard) fn build(clipboard: &Clipboard) -> gtk::Widget {
    let size = View::Files.size();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width.round() as i32, size.height.round() as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    // Thanh tìm kiếm cố định; không bao giờ bị thay thế hay reset trong NotifyView.
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Tìm kiếm clipboard…"));
    entry.set_size_request(ENTRY_W.round() as i32, TOOLBAR_H.round() as i32);
    fixed.put(&entry, ENTRY_X, TOOLBAR_Y);

    let clip_query = clipboard.clone();
    entry.connect_changed(move |e| {
        clip_query.set_query(e.text().to_string());
    });

    // Nút chip "Xoá hết" (dùng gtk::Box + GestureClick, không dùng gtk::Button).
    let clear_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    clear_chip.add_css_class("clear-chip");
    clear_chip.set_size_request(CLEAR_W.round() as i32, TOOLBAR_H.round() as i32);
    let clear_label = gtk::Label::new(Some("Xoá hết"));
    clear_label.set_hexpand(true);
    clear_label.set_vexpand(true);
    clear_label.set_halign(gtk::Align::Center);
    clear_label.set_valign(gtk::Align::Center);
    clear_chip.append(&clear_label);
    fixed.put(&clear_chip, CLEAR_X, TOOLBAR_Y);

    let has_unpinned_flag = Rc::new(Cell::new(false));
    let clear_flag = Rc::clone(&has_unpinned_flag);
    let clip_clear = clipboard.clone();
    let clear_click = gtk::GestureClick::new();
    clear_click.connect_released(move |_, _, _, _| {
        if clear_flag.get() {
            clip_clear.clear_unpinned();
        }
    });
    clear_chip.add_controller(clear_click);

    // Danh sách cuộn dọc: kết thúc tại y = 195 px để chừa 30 px bo góc dưới của panel.
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, ROW_SPACING);
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .kinetic_scrolling(false)
        .child(&list_box)
        .build();
    scrolled.set_size_request(LIST_W.round() as i32, LIST_H.round() as i32);
    fixed.put(&scrolled, LIST_X, LIST_Y);

    // Đồng bộ focus của gtk::Entry theo vòng đời visible & active của View::Files.
    let sync_entry_focus = {
        let entry = entry.clone();
        move |lc: ClipboardLifecycle| {
            let can_focus = should_entry_accept_focus(lc);
            if !can_focus {
                if let Some(root) = entry.root()
                    && let Some(focused) = root.focus()
                    && (focused == entry || focused.is_ancestor(&entry))
                {
                    root.set_focus(gtk::Widget::NONE);
                }
                entry.set_can_focus(false);
            } else {
                entry.set_can_focus(true);
            }
        }
    };
    sync_entry_focus(clipboard.lifecycle());

    let fixed_weak_lc = fixed.downgrade();
    clipboard.on_lifecycle_change(move |lc| {
        if fixed_weak_lc.upgrade().is_none() {
            return;
        }
        sync_entry_focus(lc);
    });

    // Cập nhật danh sách hàng và trạng thái chip "Xoá hết" khi dữ liệu hoặc query thay đổi.
    let render_snapshot = {
        let list_box = list_box.clone();
        let clear_chip = clear_chip.clone();
        let has_unpinned_flag = Rc::clone(&has_unpinned_flag);
        let clipboard = clipboard.clone();
        move |snap: &ClipboardViewSnapshot| {
            has_unpinned_flag.set(snap.has_unpinned);
            if snap.has_unpinned {
                clear_chip.remove_css_class("disabled");
                clear_chip.set_cursor_from_name(Some("pointer"));
            } else {
                clear_chip.add_css_class("disabled");
                clear_chip.set_cursor_from_name(None);
            }

            while let Some(child) = list_box.first_child() {
                list_box.remove(&child);
            }

            if snap.entries.is_empty() {
                let empty = gtk::Label::new(Some(empty_state_message(&snap.query)));
                empty.add_css_class("empty-label");
                empty.set_hexpand(true);
                empty.set_vexpand(true);
                empty.set_halign(gtk::Align::Center);
                empty.set_valign(gtk::Align::Center);
                empty.set_size_request(-1, LIST_H.round() as i32);
                list_box.append(&empty);
                return;
            }

            for entry_item in &snap.entries {
                list_box.append(&build_row(entry_item, &clipboard));
            }
        }
    };

    render_snapshot(&clipboard.view_snapshot());

    let fixed_weak_state = fixed.downgrade();
    clipboard.on_state_change(move |snap| {
        if fixed_weak_state.upgrade().is_none() {
            return;
        }
        render_snapshot(snap);
    });

    fixed.upcast()
}

fn build_row(item: &ClipboardEntry, clipboard: &Clipboard) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, pt_i32(6.0));
    row.add_css_class("clip-row");
    row.set_size_request(-1, ROW_H);
    row.set_cursor_from_name(Some("pointer"));

    let preview = gtk::Label::new(Some(&item.preview));
    preview.add_css_class("clip-preview");
    preview.set_ellipsize(pango::EllipsizeMode::End);
    preview.set_single_line_mode(true);
    preview.set_xalign(0.0);
    preview.set_yalign(0.5);
    preview.set_hexpand(true);
    preview.set_width_chars(1);
    preview.set_max_width_chars(1);
    row.append(&preview);

    let entry_id = item.id;

    // Chip ghim: Capture + Claimed khi bấm để chặn gesture Bubble của hàng.
    let pin_chip = make_row_chip(
        pin_glyph(item.pinned),
        if item.pinned { &["pinned"] } else { &[] },
        {
            let clip = clipboard.clone();
            move || clip.toggle_pin(entry_id)
        },
    );
    row.append(&pin_chip);

    // Chip xoá: Capture + Claimed khi bấm để chặn gesture Bubble của hàng.
    let del_chip = make_row_chip("×", &[], {
        let clip = clipboard.clone();
        move || clip.delete_entry(entry_id)
    });
    row.append(&del_chip);

    let row_click = gtk::GestureClick::new();
    let clip_sel = clipboard.clone();
    row_click.connect_released(move |_, _, _, _| {
        clip_sel.select_entry(entry_id);
    });
    row.add_controller(row_click);

    row
}

fn make_row_chip(
    glyph: &str,
    extra_classes: &[&str],
    on_click: impl Fn() + 'static,
) -> gtk::Box {
    let chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    chip.add_css_class("clip-chip");
    for cls in extra_classes {
        chip.add_css_class(cls);
    }
    chip.set_size_request(CHIP_W, CHIP_H);
    chip.set_hexpand(false);
    chip.set_halign(gtk::Align::End);
    chip.set_valign(gtk::Align::Center);
    chip.set_cursor_from_name(Some("pointer"));

    let lbl = gtk::Label::new(Some(glyph));
    lbl.set_hexpand(false);
    lbl.set_vexpand(false);
    lbl.set_halign(gtk::Align::Center);
    lbl.set_valign(gtk::Align::Center);
    chip.append(&lbl);

    let gesture = gtk::GestureClick::new();
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    gesture.connect_pressed(|g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
    });
    gesture.connect_released(move |_, _, _, _| {
        on_click();
    });
    chip.add_controller(gesture);

    chip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_strictly_scoped_under_nusa_clipboard_and_avoids_button_rules() {
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() || !line.contains('{') {
                continue;
            }
            let selector_part = line.split('{').next().unwrap_or("");
            for sel in selector_part.split(',') {
                let trimmed = sel.trim();
                assert!(
                    trimmed.starts_with(".nusa-clipboard"),
                    "selector không cô lập dưới .nusa-clipboard: {trimmed}"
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
        let view_size = View::Files.size();
        assert_eq!(view_size.width, 625.0);
        assert_eq!(view_size.height, 225.0);
        assert!(LIST_Y + LIST_H <= view_size.height - crate::metrics::EXPANDED_RADIUS);
        assert_eq!(LIST_Y + LIST_H, 195.0);
    }

    #[test]
    fn pure_view_helpers_match_expected_states() {
        assert_eq!(empty_state_message(""), "Chưa có mục clipboard nào");
        assert_eq!(empty_state_message("   "), "Chưa có mục clipboard nào");
        assert_eq!(empty_state_message("abc"), "Không tìm thấy kết quả");
        assert_eq!(pin_glyph(true), "★");
        assert_eq!(pin_glyph(false), "☆");

        assert!(!should_entry_accept_focus(ClipboardLifecycle {
            visible: false,
            files_active: false,
        }));
        assert!(!should_entry_accept_focus(ClipboardLifecycle {
            visible: true,
            files_active: false,
        }));
        assert!(!should_entry_accept_focus(ClipboardLifecycle {
            visible: false,
            files_active: true,
        }));
        assert!(should_entry_accept_focus(ClipboardLifecycle {
            visible: true,
            files_active: true,
        }));
    }
}
