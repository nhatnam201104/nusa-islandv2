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
        pub(super) natural_size: Cell<i32>,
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
        fn measure(
            &self,
            _orientation: gtk::Orientation,
            _for_size: i32,
        ) -> (i32, i32, i32, i32) {
            (0, self.natural_size.get(), -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj().width() as f32;
            let h = self.obj().height() as f32;
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let r = art_corner_radius(w, h, self.radius_ratio.get());
            let bounds = graphene::Rect::new(0.0, 0.0, w, h);
            let rr = gsk::RoundedRect::from_rect(bounds, r);
            snapshot.push_rounded_clip(&rr);

            if let Some(ref tex) = *self.texture.borrow() {
                let (dx, dy, dw, dh) =
                    cover_texture_rect(w, h, tex.width().max(1) as f32, tex.height().max(1) as f32);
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
        obj.imp().natural_size.set(size);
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

/// Bán kính bo góc ảnh bìa theo tỷ lệ cạnh nhỏ hơn (`0.24`, `0.13`, `0.12`).
pub(super) fn art_corner_radius(w: f32, h: f32, ratio: f64) -> f32 {
    w.min(h) * (ratio as f32)
}

/// Hình chữ nhật vẽ texture kiểu cover-crop để ảnh không méo tỷ lệ trên khung `w × h`.
pub(super) fn cover_texture_rect(w: f32, h: f32, tw: f32, th: f32) -> (f32, f32, f32, f32) {
    let safe_tw = tw.max(1.0);
    let safe_th = th.max(1.0);
    let scale = (w / safe_tw).max(h / safe_th);
    let dw = safe_tw * scale;
    let dh = safe_th * scale;
    ((w - dw) * 0.5, (h - dh) * 0.5, dw, dh)
}

/// Chín đỉnh sin của một dải núi trong ảnh bìa tự vẽ (`art.py::album_art`).
pub(super) fn procedural_mountain_points(w: f32, h: f32, depth: f32) -> [(f32, f32); 9] {
    std::array::from_fn(|i| {
        let x = w * (i as f32) / 8.0;
        let y = h * (depth + 0.07 * ((i as f32) * 1.9 + depth * 10.0).sin());
        (x, y)
    })
}

/// Nạp ảnh bìa từ đường dẫn đĩa nếu kích thước hợp lệ và giải mã thành công bằng `gdk::Texture`.
pub(super) fn load_texture_from_path(path: &str) -> Option<gdk::Texture> {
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
        for (x, y) in procedural_mountain_points(w, h, depth) {
            b.line_to(x, y);
        }
        b.line_to(w, h);
        b.close();
        snapshot.append_fill(&b.to_path(), gsk::FillRule::Winding, &color);
    }
}

/// Hình học rãnh và phần đã chạy của thanh tiến độ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ProgressBarGeom {
    pub track: (f32, f32, f32, f32),
    pub fill: Option<(f32, f32, f32, f32)>,
    pub radius: f32,
}

/// Tính hình học rãnh và phần đã chạy của thanh tiến độ.
pub(super) fn progress_bar_rects(w: f32, h: f32, bar_h: f32, ratio: f64) -> Option<ProgressBarGeom> {
    if w <= 0.0 || h <= 0.0 || bar_h <= 0.0 {
        return None;
    }
    let y = (h - bar_h) * 0.5;
    let radius = bar_h * 0.5;
    let track = (0.0, y, w, bar_h);
    let clamped = ratio.clamp(0.0, 1.0) as f32;
    let fill = if clamped > 0.0 {
        let fill_w = (w * clamped).max(bar_h).min(w);
        Some((0.0, y, fill_w, bar_h))
    } else {
        None
    };
    Some(ProgressBarGeom {
        track,
        fill,
        radius,
    })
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
            let Some(geom) = progress_bar_rects(w, h, self.bar_height.get(), self.ratio.get())
            else {
                return;
            };

            let track_rect =
                graphene::Rect::new(geom.track.0, geom.track.1, geom.track.2, geom.track.3);
            let track_rr = gsk::RoundedRect::from_rect(track_rect, geom.radius);
            snapshot.push_rounded_clip(&track_rr);
            snapshot.append_color(&gdk::RGBA::new(1.0, 1.0, 1.0, 0.20), &track_rect);
            snapshot.pop();

            if let Some(f) = geom.fill {
                let fill_rect = graphene::Rect::new(f.0, f.1, f.2, f.3);
                let fill_rr = gsk::RoundedRect::from_rect(fill_rect, geom.radius);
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

    #[test]
    fn art_and_progress_geometry_helpers_are_exact() {
        assert!((art_corner_radius(21.0, 21.0, 0.24) - 5.04).abs() < 1e-4);
        assert!((art_corner_radius(54.0, 54.0, 0.13) - 7.02).abs() < 1e-4);
        assert!((art_corner_radius(85.0, 85.0, 0.12) - 10.2).abs() < 1e-4);

        // Ảnh 16:9 crop vào khung vuông 54×54: chiều cao 54, chiều rộng 96, lệch trái -21.
        let (dx, dy, dw, dh) = cover_texture_rect(54.0, 54.0, 160.0, 90.0);
        assert!((dx - (-21.0)).abs() < 1e-4);
        assert!(dy.abs() < 1e-4);
        assert!((dw - 96.0).abs() < 1e-4);
        assert!((dh - 54.0).abs() < 1e-4);
        assert_eq!(cover_texture_rect(21.0, 21.0, 21.0, 21.0), (0.0, 0.0, 21.0, 21.0));

        let pts = procedural_mountain_points(80.0, 80.0, 0.62);
        assert_eq!(pts[0].0, 0.0);
        assert_eq!(pts[8].0, 80.0);
        assert!(pts.iter().all(|(x, y)| x.is_finite() && y.is_finite()));

        assert!(progress_bar_rects(0.0, 14.0, 6.0, 0.5).is_none());
        let g0 = progress_bar_rects(267.0, 14.0, 6.0, 0.0).unwrap();
        assert_eq!(g0.track, (0.0, 4.0, 267.0, 6.0));
        assert_eq!(g0.fill, None);
        assert_eq!(g0.radius, 3.0);

        let g_tiny = progress_bar_rects(267.0, 14.0, 6.0, 0.001).unwrap();
        // Tỷ lệ nhỏ vẫn giữ bề rộng tối thiểu bằng `bar_h` để đầu bo tròn đẹp.
        assert_eq!(g_tiny.fill, Some((0.0, 4.0, 6.0, 6.0)));

        let g_full = progress_bar_rects(39.0, 4.0, 4.0, 1.8).unwrap();
        assert_eq!(g_full.fill, Some((0.0, 0.0, 39.0, 4.0)));
    }

    #[test]
    fn load_texture_from_path_handles_missing_valid_and_corrupt_files() {
        assert!(load_texture_from_path("/nonexistent/nusa-missing-art.png").is_none());

        let tmp = std::env::temp_dir().join(format!("nusa-parts-art-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let bad = tmp.join("bad.png");
        std::fs::write(&bad, b"not-a-png").unwrap();
        assert!(load_texture_from_path(bad.to_str().unwrap()).is_none());

        let ok = tmp.join("ok.png");
        let valid_png_1x1: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
        ];
        std::fs::write(&ok, valid_png_1x1).unwrap();
        let tex = load_texture_from_path(ok.to_str().unwrap()).expect("PNG 1x1 phải giải mã được");
        assert_eq!((tex.width(), tex.height()), (1, 1));

        // File vượt quá 4 MiB bị từ chối trước khi đọc vào RAM.
        let big = tmp.join("big.png");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len((MAX_ART_BYTES + 16) as u64).unwrap();
        assert!(load_texture_from_path(big.to_str().unwrap()).is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
