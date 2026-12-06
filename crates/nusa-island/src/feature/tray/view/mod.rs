//! Tầng giao diện GTK4 cho feature `tray` (`View::Tray`, `561 × 153 px` @ `PT_SCALE = 1.25`).
//!
//! Tuân thủ quy tắc kiến trúc:
//! - Không dùng `gtk::Button` (dùng `gtk::Box` + `gtk::GestureClick`).
//! - CSS cô lập hoàn toàn dưới `.nusa-tray`, nạp tối đa một lần cho mỗi `gdk::Display`
//!   ở `STYLE_PROVIDER_PRIORITY_USER + 1`, bỏ nền `scrolledwindow > viewport`.
//! - Chip `×` góc phải trên của thẻ dùng `PropagationPhase::Capture` + `Claimed` để không kích
//!   hoạt click mở tệp hay kéo thẻ.
//! - 0 timer, 0 tick callback khi nhàn rỗi.

use std::cell::RefCell;
use std::fs;
use std::path::Path;

use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};

use super::db::{TrayItem, parse_uri_list};
use super::{Tray, TrayViewSnapshot};
use crate::metrics::{View, pt, pt_i32, pt_px};

pub(super) const CSS_ROOT: &str = "nusa-tray";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

pub(super) const MAX_THUMBNAIL_BYTES: u64 = 8 * 1024 * 1024;

const TITLE_X: f64 = pt(12.0);
const TITLE_Y: f64 = pt(5.0);

const CLEAR_X: f64 = pt(372.0);
const CLEAR_Y: f64 = pt(4.0);
const CLEAR_W: f64 = pt(69.0);
const CLEAR_H: f64 = pt(18.0);

const DASH_X: f64 = pt(8.0);
const DASH_Y: f64 = pt(26.5);
const DASH_H: f64 = pt(87.5);

const CARD_W: i32 = pt_px(84.0) as i32;
const CARD_H: i32 = pt_px(72.0) as i32;
const CARD_SPACING: i32 = pt_i32(6.0);
const THUMB_W: i32 = pt_i32(52.0);
const THUMB_H: i32 = pt_i32(38.0);
const EMPTY_ICON_PX: i32 = pt_i32(18.0);
const MIME_ICON_PX: i32 = pt_i32(22.0);
const DEL_CHIP_PX: i32 = pt_i32(14.0);

const CSS: &str = r#"
.nusa-tray, .nusa-tray label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-tray image {
  color: rgba(255, 255, 255, 0.86);
  -gtk-icon-shadow: none;
}
.nusa-tray .tray-title {
  font-size: 13.75px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.62);
}
.nusa-tray .clear-chip {
  background: rgba(255, 255, 255, 0.10);
  border-radius: 999px;
}
.nusa-tray .clear-chip:hover {
  background: rgba(255, 255, 255, 0.20);
}
.nusa-tray .clear-chip label {
  font-size: 12.5px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.92);
}
.nusa-tray .dash {
  border: 1.5px dashed rgba(255, 255, 255, 0.22);
  border-radius: 22px;
  background: rgba(255, 255, 255, 0.02);
}
.nusa-tray .dash.dash-active {
  border-color: rgba(255, 255, 255, 0.78);
  background: rgba(255, 255, 255, 0.09);
}
.nusa-tray .empty-icon {
  color: rgba(255, 255, 255, 0.55);
}
.nusa-tray .empty-label {
  font-size: 15px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.55);
}
.nusa-tray scrolledwindow,
.nusa-tray scrolledwindow > viewport {
  background: none;
  border: none;
  box-shadow: none;
}
.nusa-tray .tray-card {
  background: rgba(255, 255, 255, 0.07);
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: 14px;
}
.nusa-tray .tray-card:hover {
  background: rgba(255, 255, 255, 0.14);
  border-color: rgba(255, 255, 255, 0.18);
}
.nusa-tray .tray-thumb {
  border-radius: 8px;
}
.nusa-tray .tray-card-name {
  font-size: 12.5px;
  font-weight: 500;
  color: rgba(255, 255, 255, 0.92);
}
.nusa-tray .tray-del-chip {
  background: rgba(18, 18, 22, 0.72);
  border-radius: 999px;
}
.nusa-tray .tray-del-chip:hover {
  background: rgba(255, 79, 69, 0.88);
}
.nusa-tray .tray-del-chip label {
  font-size: 13.75px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.92);
}
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

/// Nạp CSS `.nusa-tray` đúng một lần cho mỗi `gdk::Display` ở mức `PRIORITY_USER + 1`.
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

/// Kiểm tra điều kiện thuần xem có nên tạo thumbnail ảnh cho tệp này hay không (`<= 8 MiB`).
pub(super) fn is_thumbnail_eligible(mime_type: &str, file_size_bytes: Option<u64>) -> bool {
    mime_type.starts_with("image/")
        && file_size_bytes.is_some_and(|len| len <= MAX_THUMBNAIL_BYTES)
}

fn try_load_safe_thumbnail(item: &TrayItem, path: &Path) -> Option<gdk::Texture> {
    let meta = fs::metadata(path).ok()?;
    let size = meta.is_file().then_some(meta.len());
    if !is_thumbnail_eligible(&item.mime_type, size) {
        return None;
    }
    let file = gio::File::for_path(path);
    gdk::Texture::from_file(&file).ok()
}

/// Dựng giao diện `View::Tray` (`561 × 153 px`) cho feature `tray`.
pub(in crate::feature::tray) fn build(tray: &Tray) -> gtk::Widget {
    let size = View::Tray.size();
    let dash_w = size.width - pt(16.0);

    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width.round() as i32, size.height.round() as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    let title = gtk::Label::new(Some("Khay tệp"));
    title.add_css_class("tray-title");
    title.set_xalign(0.0);
    fixed.put(&title, TITLE_X, TITLE_Y);

    // Chip "Xoá hết" ở góc phải trên (box + GestureClick, không dùng gtk::Button).
    let clear_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    clear_chip.add_css_class("clear-chip");
    clear_chip.set_size_request(CLEAR_W.round() as i32, CLEAR_H.round() as i32);
    clear_chip.set_cursor_from_name(Some("pointer"));
    let clear_lbl = gtk::Label::new(Some("Xoá hết"));
    clear_lbl.set_hexpand(true);
    clear_lbl.set_vexpand(true);
    clear_lbl.set_halign(gtk::Align::Center);
    clear_lbl.set_valign(gtk::Align::Center);
    clear_chip.append(&clear_lbl);
    clear_chip.set_visible(false);
    fixed.put(&clear_chip, CLEAR_X, CLEAR_Y);

    let tray_clear = tray.clone();
    let clear_click = gtk::GestureClick::new();
    clear_click.connect_released(move |_, _, _, _| {
        tray_clear.clear();
    });
    clear_chip.add_controller(clear_click);

    // Khung nét đứt `.dash` tại `(pt(8.0), pt(26.5), size.width - pt(16.0), pt(87.5))`.
    let dash = gtk::Box::new(gtk::Orientation::Vertical, 0);
    dash.add_css_class("dash");
    dash.set_size_request(dash_w.round() as i32, DASH_H.round() as i32);
    dash.set_overflow(gtk::Overflow::Hidden);
    fixed.put(&dash, DASH_X, DASH_Y);

    // Trạng thái rỗng ở giữa khung `.dash`.
    let empty_box = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(5.0));
    empty_box.set_hexpand(true);
    empty_box.set_vexpand(true);
    empty_box.set_halign(gtk::Align::Center);
    empty_box.set_valign(gtk::Align::Center);

    let empty_icon = gtk::Image::from_icon_name("folder-download-symbolic");
    empty_icon.set_pixel_size(EMPTY_ICON_PX);
    empty_icon.add_css_class("empty-icon");
    empty_box.append(&empty_icon);

    let empty_label = gtk::Label::new(Some("Thả tệp vào đây"));
    empty_label.add_css_class("empty-label");
    empty_label.set_xalign(0.5);
    empty_box.append(&empty_label);
    dash.append(&empty_box);

    // Danh sách thẻ tệp cuộn ngang khi có ít nhất 1 tệp.
    let cards_box = gtk::Box::new(gtk::Orientation::Horizontal, CARD_SPACING);
    cards_box.set_halign(gtk::Align::Start);
    cards_box.set_valign(gtk::Align::Center);
    cards_box.set_margin_start(pt_i32(6.0));
    cards_box.set_margin_end(pt_i32(6.0));

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .kinetic_scrolling(false)
        .child(&cards_box)
        .build();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_margin_start(pt_i32(4.0));
    scrolled.set_margin_end(pt_i32(4.0));
    scrolled.set_visible(false);
    dash.append(&scrolled);

    attach_drop_target(&dash, tray);

    let render_snapshot = {
        let clear_chip = clear_chip.clone();
        let empty_box = empty_box.clone();
        let scrolled = scrolled.clone();
        let cards_box = cards_box.clone();
        let tray = tray.clone();
        move |snap: &TrayViewSnapshot| {
            let has_items = !snap.items.is_empty();
            clear_chip.set_visible(has_items);
            empty_box.set_visible(!has_items);
            scrolled.set_visible(has_items);

            while let Some(child) = cards_box.first_child() {
                cards_box.remove(&child);
            }
            for item in &snap.items {
                cards_box.append(&build_card(item, &tray));
            }
        }
    };

    render_snapshot(&tray.view_snapshot());

    let fixed_weak = fixed.downgrade();
    tray.on_state_change(move |snap| {
        if fixed_weak.upgrade().is_none() {
            return;
        }
        render_snapshot(snap);
    });

    fixed.upcast()
}

fn attach_drop_target(dash: &gtk::Box, tray: &Tray) {
    let drop = gtk::DropTarget::new(
        glib::Type::INVALID,
        gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK,
    );
    drop.set_types(&[gdk::FileList::static_type(), glib::Type::STRING]);

    let dash_enter = dash.downgrade();
    drop.connect_enter(move |_, _, _| {
        if let Some(d) = dash_enter.upgrade() {
            d.add_css_class("dash-active");
        }
        gdk::DragAction::COPY
    });

    drop.connect_motion(|_, _, _| gdk::DragAction::COPY);

    let dash_leave = dash.downgrade();
    drop.connect_leave(move |_| {
        if let Some(d) = dash_leave.upgrade() {
            d.remove_css_class("dash-active");
        }
    });

    let dash_drop = dash.downgrade();
    let tray_drop = tray.clone();
    drop.connect_drop(move |_, value, _, _| {
        if let Some(d) = dash_drop.upgrade() {
            d.remove_css_class("dash-active");
        }
        let uris = extract_dropped_uris(value);
        if uris.is_empty() {
            return false;
        }
        tray_drop.add_uris(uris);
        true
    });

    dash.add_controller(drop);
}

fn extract_dropped_uris(value: &glib::Value) -> Vec<String> {
    if let Ok(file_list) = value.get::<gdk::FileList>() {
        return file_list
            .files()
            .into_iter()
            .map(|f| f.uri().to_string())
            .collect();
    }
    if let Ok(text) = value.get::<String>() {
        return parse_uri_list(&text);
    }
    Vec::new()
}

fn build_card(item: &TrayItem, tray: &Tray) -> gtk::Overlay {
    let card = gtk::Overlay::new();
    card.add_css_class("tray-card");
    card.set_size_request(CARD_W, CARD_H);
    card.set_overflow(gtk::Overflow::Hidden);
    card.set_cursor_from_name(Some("pointer"));
    card.set_tooltip_text(Some(&item.display_name));

    let content = gtk::Box::new(gtk::Orientation::Vertical, pt_i32(4.0));
    content.set_hexpand(true);
    content.set_vexpand(true);
    content.set_halign(gtk::Align::Fill);
    content.set_valign(gtk::Align::Center);
    content.set_margin_start(pt_i32(6.0));
    content.set_margin_end(pt_i32(6.0));
    content.set_margin_top(pt_i32(6.0));
    content.set_margin_bottom(pt_i32(5.0));

    let preview_holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    preview_holder.set_size_request(THUMB_W, THUMB_H);
    preview_holder.set_halign(gtk::Align::Center);
    preview_holder.set_valign(gtk::Align::Center);
    preview_holder.set_overflow(gtk::Overflow::Hidden);
    preview_holder.add_css_class("tray-thumb");

    if let Some(path) = item.local_path()
        && let Some(texture) = try_load_safe_thumbnail(item, &path)
    {
        let pic = gtk::Picture::for_paintable(&texture);
        pic.set_size_request(THUMB_W, THUMB_H);
        pic.set_can_shrink(true);
        pic.set_content_fit(gtk::ContentFit::Contain);
        pic.set_halign(gtk::Align::Center);
        pic.set_valign(gtk::Align::Center);
        preview_holder.append(&pic);
    } else {
        let gicon = gio::content_type_get_symbolic_icon(&item.mime_type);
        let icon = gtk::Image::from_gicon(&gicon);
        icon.set_pixel_size(MIME_ICON_PX);
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        preview_holder.append(&icon);
    }
    content.append(&preview_holder);

    let name_lbl = gtk::Label::new(Some(&item.display_name));
    name_lbl.add_css_class("tray-card-name");
    name_lbl.set_ellipsize(pango::EllipsizeMode::Middle);
    name_lbl.set_single_line_mode(true);
    name_lbl.set_hexpand(true);
    name_lbl.set_width_chars(1);
    name_lbl.set_max_width_chars(1);
    name_lbl.set_xalign(0.5);
    content.append(&name_lbl);

    card.set_child(Some(&content));

    // Chip `×` góc phải trên: Capture + Claimed để không kích hoạt click mở tệp hay kéo thẻ.
    let del_chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    del_chip.add_css_class("tray-del-chip");
    del_chip.set_size_request(DEL_CHIP_PX, DEL_CHIP_PX);
    del_chip.set_halign(gtk::Align::End);
    del_chip.set_valign(gtk::Align::Start);
    del_chip.set_margin_top(pt_i32(3.0));
    del_chip.set_margin_end(pt_i32(3.0));
    del_chip.set_cursor_from_name(Some("pointer"));

    let del_lbl = gtk::Label::new(Some("×"));
    del_lbl.set_hexpand(true);
    del_lbl.set_vexpand(true);
    del_lbl.set_halign(gtk::Align::Center);
    del_lbl.set_valign(gtk::Align::Center);
    del_chip.append(&del_lbl);

    let item_id = item.id;
    let del_gesture = gtk::GestureClick::new();
    del_gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    del_gesture.connect_pressed(|g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
    });
    let tray_del = tray.clone();
    del_gesture.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        tray_del.delete_item(item_id);
    });
    del_chip.add_controller(del_gesture);
    card.add_overlay(&del_chip);

    // Click thẻ để mở tệp bằng ứng dụng mặc định.
    let click = gtk::GestureClick::new();
    let uri_open = item.uri.clone();
    click.connect_released(move |_, _, _, _| {
        let uri = uri_open.clone();
        glib::MainContext::ref_thread_default().spawn_local(async move {
            let _ =
                gio::AppInfo::launch_default_for_uri_future(&uri, gio::AppLaunchContext::NONE)
                    .await;
        });
    });
    card.add_controller(click);

    // DragSource kéo ngược tệp từ khay ra ứng dụng khác.
    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::COPY);
    let uri_drag = item.uri.clone();
    drag.connect_prepare(move |_, _, _| {
        let file = gio::File::for_uri(&uri_drag);
        let file_list = gdk::FileList::from_array(&[file]);
        Some(gdk::ContentProvider::for_value(&file_list.to_value()))
    });
    let card_weak = card.downgrade();
    drag.connect_drag_begin(move |source, _| {
        if let Some(w) = card_weak.upgrade() {
            let paintable = gtk::WidgetPaintable::new(Some(&w));
            source.set_icon(Some(&paintable), 0, 0);
        }
    });
    card.add_controller(drag);

    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_strictly_scoped_under_nusa_tray_and_avoids_button_rules() {
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() || !line.contains('{') {
                continue;
            }
            let selector_part = line.split('{').next().unwrap_or("");
            for sel in selector_part.split(',') {
                let trimmed = sel.trim();
                assert!(
                    trimmed.starts_with(".nusa-tray"),
                    "selector không cô lập dưới .nusa-tray: {trimmed}"
                );
                assert!(
                    !trimmed.contains("button"),
                    "không được dùng rule cho gtk::Button: {trimmed}"
                );
            }
        }
    }

    #[test]
    fn geometry_matches_spec_and_fits_panel_bounds() {
        let size = View::Tray.size();
        assert_eq!(size.width, 561.0);
        assert_eq!(size.height, 153.0);

        let dash_w = size.width - pt(16.0);
        assert_eq!(DASH_X, 10.0);
        assert_eq!(DASH_Y, 33.125);
        assert_eq!(dash_w, 541.0);
        assert_eq!(DASH_H, 109.375);
        assert!(DASH_X + dash_w <= size.width);
        assert!(DASH_Y + DASH_H < size.height);

        assert_eq!(CLEAR_X, 465.0);
        assert_eq!(CLEAR_Y, 5.0);
        assert_eq!(CLEAR_W, 86.25);
        assert_eq!(CLEAR_H, 22.5);
        assert_eq!(CARD_W, 105);
        assert_eq!(CARD_H, 90);
        assert!(CLEAR_X + CLEAR_W <= size.width);
        const {
            assert!(CLEAR_Y + CLEAR_H <= DASH_Y);
            assert!(CARD_H < DASH_H as i32);
        }
    }

    #[test]
    fn thumbnail_eligibility_respects_mime_and_8mib_limit() {
        assert!(is_thumbnail_eligible("image/png", Some(1024)));
        assert!(is_thumbnail_eligible("image/jpeg", Some(MAX_THUMBNAIL_BYTES)));
        assert!(!is_thumbnail_eligible(
            "image/png",
            Some(MAX_THUMBNAIL_BYTES + 1)
        ));
        assert!(!is_thumbnail_eligible("image/png", None));
        assert!(!is_thumbnail_eligible("text/plain", Some(128)));
        assert!(!is_thumbnail_eligible("application/pdf", Some(100)));
    }
}
