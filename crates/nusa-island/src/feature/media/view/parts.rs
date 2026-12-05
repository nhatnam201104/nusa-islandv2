//! Các thành phần giao diện dùng chung cho dạng thu gọn, màn nhạc và ô Media (tương đương `media_parts.py` + `art.py`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, pango};

use super::super::art::{MAX_ART_BYTES, decode_texture};
use super::super::mpris::PlaybackStatus;
use super::super::state::PlayerSnapshot;

/// Định dạng mili-giây thành `m:ss` (hoặc `h:mm:ss` nếu ≥ 1 giờ).
pub(super) fn format_duration(ms: u64) -> String {
    let total_s = ms / 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let s = total_s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Chuỗi thời gian đã phát và thời gian còn lại (hoặc rỗng khi không biết độ dài bài).
pub(super) fn format_timeline(pos_ms: u64, length_ms: Option<u64>) -> (String, String, f64) {
    let Some(len) = length_ms.filter(|&l| l > 0) else {
        return (String::new(), String::new(), 0.0);
    };
    let clamped = pos_ms.min(len);
    let remaining = len.saturating_sub(clamped);
    let ratio = (clamped as f64 / len as f64).clamp(0.0, 1.0);
    (
        format_duration(clamped),
        format!("-{}", format_duration(remaining)),
        ratio,
    )
}

/// Tạo nhãn GTK4 theo các class CSS của `.nusa-media`.
pub(super) fn make_label(
    text: &str,
    classes: &[&str],
    xalign: f32,
    ellipsize: bool,
) -> gtk::Label {
    let lbl = gtk::Label::new(Some(text));
    lbl.set_xalign(xalign);
    lbl.set_yalign(0.5);
    for cls in classes {
        lbl.add_css_class(cls);
    }
    if ellipsize {
        lbl.set_ellipsize(pango::EllipsizeMode::End);
    }
    lbl
}

/// Tạo icon GTK4 với kích thước `pixel_size` và danh sách class CSS.
pub(super) fn make_icon(name: &str, size: i32, classes: &[&str]) -> gtk::Image {
    let img = gtk::Image::from_icon_name(name);
    img.set_pixel_size(size);
    for cls in classes {
        img.add_css_class(cls);
    }
    img
}

/// Đặt widget vào `gtk::Fixed` tại `(x, y)` với kích thước yêu cầu tuỳ chọn.
pub(super) fn place(
    fixed: &gtk::Fixed,
    widget: &impl IsA<gtk::Widget>,
    x: f64,
    y: f64,
    w: Option<f64>,
    h: Option<f64>,
) {
    if w.is_some() || h.is_some() {
        let rw = w.map_or(-1, |v| v.round() as i32);
        let rh = h.map_or(-1, |v| v.round() as i32);
        widget.set_size_request(rw, rh);
    }
    fixed.put(widget, x, y);
}

/// Đặt nhãn chữ theo mép trái `x` và tâm dọc `center_y` (khớp `place_text` trong `ui.py`).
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

/// Đặt widget căn theo tâm `(cx, cy)` với vùng bấm `w × h` (khớp `place_center` trong `ui.py`).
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

/// Nút bấm biểu tượng dựng từ `gtk::Box` + `gtk::Image` + `gtk::GestureClick` (tuyệt đối không dùng `gtk::Button`).
#[derive(Clone)]
pub(super) struct IconActionButton {
    container: gtk::Box,
    icon: gtk::Image,
    enabled: Rc<Cell<bool>>,
}

impl IconActionButton {
    pub(super) fn new(
        icon_name: &str,
        pixel_size: i32,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let icon = make_icon(icon_name, pixel_size, &[]);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        container.append(&icon);

        let enabled = Rc::new(Cell::new(false));
        let enabled_click = Rc::clone(&enabled);
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            if enabled_click.get() {
                on_press();
            }
        });
        container.add_controller(click);

        Self {
            container,
            icon,
            enabled,
        }
    }

    pub(super) fn widget(&self) -> &gtk::Box {
        &self.container
    }

    pub(super) fn set_icon_name(&self, name: &str) {
        self.icon.set_icon_name(Some(name));
    }

    pub(super) fn set_enabled(&self, on: bool) {
        self.enabled.set(on);
        if on {
            self.icon.remove_css_class("faint");
            self.container.set_cursor_from_name(Some("pointer"));
        } else {
            self.icon.add_css_class("faint");
            self.container.set_cursor_from_name(None);
        }
    }

    pub(super) fn set_orange(&self, active: bool) {
        if active {
            self.icon.remove_css_class("dim");
            self.icon.add_css_class("orange");
        } else {
            self.icon.remove_css_class("orange");
            self.icon.add_css_class("dim");
        }
    }

    pub(super) fn clear_dim(&self) {
        self.icon.remove_css_class("dim");
    }
}

/// Kiểm tra player chính có thể thực hiện nút Play/Pause hiện tại hay không.
pub(super) fn can_toggle_playback(snap: &PlayerSnapshot) -> bool {
    snap.has_player
        && if snap.status == PlaybackStatus::Playing {
            snap.can.pause
        } else {
            snap.can.play
        }
}

// ---------- Widget ảnh bìa (texture đã giải mã hoặc ảnh tự vẽ mặc định theo `art.py`) ----------

mod art_imp {
    use super::*;

    #[derive(Default)]
    pub struct ArtWidget {
        pub(super) radius_ratio: Cell<f64>,
        pub(super) current_path: RefCell<Option<String>>,
        pub(super) texture: RefCell<Option<gdk::Texture>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ArtWidget {
        const NAME: &'static str = "NusaMediaArtWidget";
        type Type = super::ArtWidget;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for ArtWidget {}

    impl WidgetImpl for ArtWidget {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj().width() as f32;
            let h = self.obj().height() as f32;
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let r = w.min(h) * (self.radius_ratio.get() as f32);
            let bounds = graphene::Rect::new(0.0, 0.0, w, h);
            let rr = gsk::RoundedRect::from_rect(bounds, r);
            snapshot.push_rounded_clip(&rr);

            if let Some(ref tex) = *self.texture.borrow() {
                let tw = tex.width().max(1) as f32;
                let th = tex.height().max(1) as f32;
                let scale = (w / tw).max(h / th);
                let dw = tw * scale;
                let dh = th * scale;
                let dx = (w - dw) * 0.5;
                let dy = (h - dh) * 0.5;
                snapshot.append_texture(tex, &graphene::Rect::new(dx, dy, dw, dh));
            } else {
                draw_procedural_art(snapshot, w, h);
            }

            snapshot.pop();
        }
    }
}

glib::wrapper! {
    /// Widget vẽ ảnh bìa bo góc: dùng `gdk::Texture` khi có đường dẫn hợp lệ, fallback về ảnh tự vẽ `art.py`.
    pub struct ArtWidget(ObjectSubclass<art_imp::ArtWidget>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ArtWidget {
    pub(super) fn new(size: i32, radius_ratio: f64) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().radius_ratio.set(radius_ratio);
        obj.set_size_request(size, size);
        obj
    }

    /// Cập nhật đường dẫn ảnh bìa; chỉ giải mã lại và gọi `queue_draw()` khi đường dẫn thật sự đổi.
    pub(super) fn set_art_path(&self, path: Option<&str>) {
        let imp = self.imp();
        if imp.current_path.borrow().as_deref() == path {
            return;
        }
        *imp.current_path.borrow_mut() = path.map(str::to_owned);
        let tex = path.and_then(load_texture_from_path);
        *imp.texture.borrow_mut() = tex;
        self.queue_draw();
    }
}

fn load_texture_from_path(path: &str) -> Option<gdk::Texture> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_ART_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    decode_texture(&bytes).ok()
}

/// Vẽ ảnh bìa trừu tượng khớp `spikes/notch-window/extension/nook/art.py::album_art`:
/// nền chuyển đỏ cam → tím, mặt trời vàng và hai dải núi sin.
fn draw_procedural_art(snapshot: &gtk::Snapshot, w: f32, h: f32) {
    let bounds = graphene::Rect::new(0.0, 0.0, w, h);
    let stops = [
        gsk::ColorStop::new(0.0, gdk::RGBA::new(0.96, 0.42, 0.25, 1.0)),
        gsk::ColorStop::new(0.55, gdk::RGBA::new(0.62, 0.16, 0.42, 1.0)),
        gsk::ColorStop::new(1.0, gdk::RGBA::new(0.15, 0.10, 0.36, 1.0)),
    ];
    snapshot.append_linear_gradient(
        &bounds,
        &graphene::Point::new(0.0, 0.0),
        &graphene::Point::new(w * 0.4, h),
        &stops,
    );

    let sun = gsk::PathBuilder::new();
    sun.add_circle(&graphene::Point::new(w * 0.62, h * 0.38), w * 0.17);
    snapshot.append_fill(
        &sun.to_path(),
        gsk::FillRule::Winding,
        &gdk::RGBA::new(1.0, 0.86, 0.55, 0.92),
    );

    let mountains = [
        (0.62_f32, gdk::RGBA::new(0.30, 0.10, 0.38, 0.90)),
        (0.74_f32, gdk::RGBA::new(0.10, 0.06, 0.22, 0.95)),
    ];
    for (depth, color) in mountains {
        let b = gsk::PathBuilder::new();
        b.move_to(0.0, h);
        for i in 0..=8 {
            let x = w * (i as f32) / 8.0;
            let y = h * (depth + 0.07 * ((i as f32) * 1.9 + depth * 10.0).sin());
            b.line_to(x, y);
        }
        b.line_to(w, h);
        b.close();
        snapshot.append_fill(&b.to_path(), gsk::FillRule::Winding, &color);
    }
}

// ---------- Thanh tiến độ tự vẽ (không gây `queue_resize` mỗi giây) ----------

mod progress_imp {
    use super::*;

    #[derive(Default)]
    pub struct ProgressWidget {
        pub(super) bar_height: Cell<f32>,
        pub(super) ratio: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProgressWidget {
        const NAME: &'static str = "NusaMediaProgressWidget";
        type Type = super::ProgressWidget;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for ProgressWidget {}

    impl WidgetImpl for ProgressWidget {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj().width() as f32;
            let h = self.obj().height() as f32;
            let bh = self.bar_height.get();
            if w <= 0.0 || h <= 0.0 || bh <= 0.0 {
                return;
            }
            let y = (h - bh) * 0.5;
            let r = bh * 0.5;

            let track_rect = graphene::Rect::new(0.0, y, w, bh);
            let track_rr = gsk::RoundedRect::from_rect(track_rect, r);
            snapshot.push_rounded_clip(&track_rr);
            snapshot.append_color(&gdk::RGBA::new(1.0, 1.0, 1.0, 0.20), &track_rect);
            snapshot.pop();

            let ratio = self.ratio.get().clamp(0.0, 1.0) as f32;
            if ratio > 0.0 {
                let fill_w = (w * ratio).max(bh).min(w);
                let fill_rect = graphene::Rect::new(0.0, y, fill_w, bh);
                let fill_rr = gsk::RoundedRect::from_rect(fill_rect, r);
                snapshot.push_rounded_clip(&fill_rr);
                snapshot.append_color(&gdk::RGBA::new(1.0, 1.0, 1.0, 0.78), &fill_rect);
                snapshot.pop();
            }
        }
    }
}

glib::wrapper! {
    /// Thanh tiến độ vẽ trực tiếp bằng GSK (`track` + `fill` bo tròn), hỗ trợ vùng bấm cao hơn phần vẽ.
    pub struct ProgressWidget(ObjectSubclass<progress_imp::ProgressWidget>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ProgressWidget {
    pub(super) fn new(width: i32, hit_height: i32, bar_height: f32) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().bar_height.set(bar_height);
        obj.set_size_request(width, hit_height);
        obj
    }

    pub(super) fn set_ratio(&self, ratio: f64) {
        let clamped = ratio.clamp(0.0, 1.0);
        if (self.imp().ratio.get() - clamped).abs() > 1e-4 {
            self.imp().ratio.set(clamped);
            self.queue_draw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::media::mpris::CanControls;

    #[test]
    fn formats_duration_and_timeline_accurately() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(70_000), "1:10");
        assert_eq!(format_duration(3_665_000), "1:01:05");

        let (el, rem, ratio) = format_timeline(70_000, Some(215_000));
        assert_eq!(el, "1:10");
        assert_eq!(rem, "-2:25");
        assert!((ratio - (70_000.0 / 215_000.0)).abs() < 1e-6);

        // Quá độ dài bị kẹp an toàn về cuối bài.
        let (el_end, rem_end, ratio_end) = format_timeline(300_000, Some(200_000));
        assert_eq!(el_end, "3:20");
        assert_eq!(rem_end, "-0:00");
        assert_eq!(ratio_end, 1.0);

        // Không biết độ dài → rỗng để ẩn thanh tiến độ.
        assert_eq!(
            format_timeline(10_000, None),
            (String::new(), String::new(), 0.0)
        );
        assert_eq!(
            format_timeline(10_000, Some(0)),
            (String::new(), String::new(), 0.0)
        );
    }

    #[test]
    fn can_toggle_playback_respects_status_and_capabilities() {
        let mut snap = PlayerSnapshot::default();
        assert!(!can_toggle_playback(&snap));

        snap.has_player = true;
        snap.status = PlaybackStatus::Paused;
        snap.can = CanControls {
            play: true,
            pause: false,
            ..CanControls::default()
        };
        assert!(can_toggle_playback(&snap));

        snap.status = PlaybackStatus::Playing;
        assert!(!can_toggle_playback(&snap));
        snap.can.pause = true;
        assert!(can_toggle_playback(&snap));
    }
}
