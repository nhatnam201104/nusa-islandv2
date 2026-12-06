//! Tầng giao diện GTK4 cho feature `media` (Mốc 2, T7–T9).
//!
//! Cung cấp CSS cô lập dưới `.nusa-media` (không dùng `gtk::Button`, nạp một lần trên mỗi
//! `gdk::Display` ở `STYLE_PROVIDER_PRIORITY_USER + 1`) và hàm gắn cuộn đổi bài `ScrollAccumulator`.

pub(super) mod collapsed;
pub(super) mod home_slot;
pub(super) mod music;
pub(super) mod parts;

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use super::Media;
use super::gesture::{ScrollAccumulator, ScrollAction};
use super::mpris::PlaybackStatus;
use super::protocol::ControlAction;
use super::state::PlayerSnapshot;

/// Class gốc bắt buộc trên mọi widget đỉnh trả về từ `build_collapsed`, `build_view`, `build_home_slot`.
pub(super) const CSS_ROOT: &str = "nusa-media";

const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

const CSS: &str = r#"
.nusa-media, .nusa-media label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  font-feature-settings: "tnum";
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-media image {
  color: rgba(255, 255, 255, 0.86);
  -gtk-icon-shadow: none;
}
.nusa-media .t9  { font-size: 11.25px; }
.nusa-media .t11 { font-size: 13.75px; }
.nusa-media .t12 { font-size: 15px; }
.nusa-media .t13 { font-size: 16.25px; }
.nusa-media .t14 { font-size: 17.5px; }
.nusa-media .t15 { font-size: 18.75px; }
.nusa-media .w5  { font-weight: 500; }
.nusa-media .w6  { font-weight: 600; }
.nusa-media .w7  { font-weight: 700; }
.nusa-media .dim,   .nusa-media image.dim   { color: rgba(255, 255, 255, 0.55); }
.nusa-media .faint, .nusa-media image.faint { color: rgba(255, 255, 255, 0.32); }
.nusa-media .orange, .nusa-media image.orange { color: #ff9f1c; }
.nusa-media .chip-orange { background: rgba(255, 159, 28, 0.20); border-radius: 999px; }
.nusa-media .track { background: rgba(255, 255, 255, 0.20); border-radius: 999px; }
.nusa-media .fill  { background: rgba(255, 255, 255, 0.78); border-radius: 999px; }
"#;

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

/// Nạp CSS `.nusa-media` đúng một lần cho mỗi `gdk::Display` khi dựng widget (không gọi trong `new`/`start`).
pub(super) fn ensure_css(widget: &impl IsA<gtk::Widget>) {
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

/// Kiểm tra thao tác cuộn có được phép xử lý theo trạng thái player hiện tại hay không.
pub(super) fn should_handle_scroll(snap: &PlayerSnapshot, require_playing: bool) -> bool {
    snap.has_player && (!require_playing || snap.status == PlaybackStatus::Playing)
}

/// Quy đổi hành động cuộn thành lệnh điều khiển MPRIS.
pub(super) fn scroll_action_to_control(action: ScrollAction) -> ControlAction {
    match action {
        ScrollAction::Next => ControlAction::Next,
        ScrollAction::Prev => ControlAction::Prev,
    }
}

/// Gắn `EventControllerScroll` (`BOTH_AXES`) dùng chung một `ScrollAccumulator` để cuộn đổi bài.
/// Khi `require_playing` là `true` (dạng thu gọn), chỉ xử lý cuộn khi media đang giữ activity (`Playing`).
pub(super) fn attach_scroll_controller(
    widget: &impl IsA<gtk::Widget>,
    media: Media,
    acc: Rc<RefCell<ScrollAccumulator>>,
    require_playing: bool,
) {
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    scroll.connect_scroll(move |ctrl, dx, dy| {
        let snap = media.snapshot();
        if !should_handle_scroll(&snap, require_playing) {
            return glib::Propagation::Proceed;
        }
        let is_discrete = ctrl.unit() == gdk::ScrollUnit::Wheel
            || ctrl
                .current_event()
                .and_then(|ev| ev.downcast::<gdk::ScrollEvent>().ok())
                .is_some_and(|se| se.direction() != gdk::ScrollDirection::Smooth);
        let action = acc.borrow_mut().on_scroll(
            dx,
            dy,
            is_discrete,
            super::now_ms(),
            snap.can.next,
            snap.can.prev,
        );
        match action {
            Some(act) => {
                media.send_command(scroll_action_to_control(act));
                glib::Propagation::Stop
            }
            None => glib::Propagation::Proceed,
        }
    });
    widget.add_controller(scroll);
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
                    trimmed.starts_with(".nusa-media"),
                    "selector không cô lập dưới .nusa-media: {trimmed}"
                );
                assert!(
                    !trimmed.contains("button"),
                    "không được dùng rule cho gtk::Button: {trimmed}"
                );
            }
        }
    }

    #[test]
    fn scroll_gating_and_action_mapping_work_without_gtk() {
        let mut snap = PlayerSnapshot::default();
        assert!(!should_handle_scroll(&snap, false));
        assert!(!should_handle_scroll(&snap, true));

        snap.has_player = true;
        snap.status = PlaybackStatus::Paused;
        assert!(should_handle_scroll(&snap, false));
        assert!(!should_handle_scroll(&snap, true));

        snap.status = PlaybackStatus::Playing;
        assert!(should_handle_scroll(&snap, false));
        assert!(should_handle_scroll(&snap, true));

        assert_eq!(
            scroll_action_to_control(ScrollAction::Next),
            ControlAction::Next
        );
        assert_eq!(
            scroll_action_to_control(ScrollAction::Prev),
            ControlAction::Prev
        );
    }
}
