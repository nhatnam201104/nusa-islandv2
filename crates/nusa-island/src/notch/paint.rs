//! Đổi dữ liệu hình (`shape`) sang lệnh vẽ GSK.

use gtk::prelude::*;
use gtk::{gdk, graphene, gsk};

use crate::layout;
use crate::shape::{self, Fill, Outline, Rect, Rgba, Segment};

/// Lớp nền trong suốt phủ cả surface, vẽ mọi khung.
///
/// Không có nó thì lúc notch ẩn cây render rỗng, GTK bỏ qua bước render và commit surface không
/// kèm buffer: lần đầu thì Mutter không bao giờ map cửa sổ, về sau thì khung cuối của chuyển động
/// thu gọn bị giữ lại trên màn hình. Broadway không lộ lỗi này, chỉ gnome-shell thật (T4) mới thấy.
pub fn draw_clear_surface(snapshot: &gtk::Snapshot, width: f64, height: f64) {
    snapshot.append_color(
        &gdk::RGBA::TRANSPARENT,
        &graphene::Rect::new(0.0, 0.0, width as f32, height as f32),
    );
}

fn rgba(c: Rgba) -> gdk::RGBA {
    gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, c.a as f32)
}

fn grect(r: Rect) -> graphene::Rect {
    graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

fn path(segments: &[Segment]) -> gsk::Path {
    let b = gsk::PathBuilder::new();
    for seg in segments {
        match *seg {
            Segment::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            Segment::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            Segment::ConicTo { ctrl, end, weight } => b.conic_to(
                ctrl.x as f32,
                ctrl.y as f32,
                end.x as f32,
                end.y as f32,
                weight as f32,
            ),
            Segment::Close => b.close(),
        }
    }
    b.to_path()
}

/// Nền của notch. Viền sáng vẽ riêng ([`draw_rim`]), sau nội dung, để nội dung không đè lên.
pub fn draw_outline(snapshot: &gtk::Snapshot, outline: &Outline) {
    if !outline.is_drawable() {
        return;
    }
    let o = outline.clamped();
    let body = path(&shape::outline_path(&o));
    match shape::fill(&o) {
        Fill::Solid(c) => snapshot.append_fill(&body, gsk::FillRule::Winding, &rgba(c)),
        Fill::Gradient(stops) => {
            let stops: Vec<gsk::ColorStop> = stops
                .iter()
                .map(|s| gsk::ColorStop::new(s.offset as f32, rgba(s.color)))
                .collect();
            snapshot.push_fill(&body, gsk::FillRule::Winding);
            snapshot.append_linear_gradient(
                &grect(o.bounds()),
                &graphene::Point::new(0.0, 0.0),
                &graphene::Point::new(0.0, o.height as f32),
                &stops,
            );
            snapshot.pop();
        }
    }
}

pub fn draw_rim(snapshot: &gtk::Snapshot, outline: &Outline) {
    if !outline.is_drawable() {
        return;
    }
    if let Some((rim, alpha)) = shape::rim(&outline.clamped()) {
        let color = gdk::RGBA::new(1.0, 1.0, 1.0, alpha as f32);
        snapshot.append_stroke(&path(&rim), &gsk::Stroke::new(1.0), &color);
    }
}

/// Cắt nội dung theo hình notch: theo đường viền khi đang co giãn, chữ nhật bo góc của thân khi
/// đã đứng yên (rẻ hơn, và nội dung không bao giờ nằm trong tai). Gọi `pop()` một lần sau đó.
pub fn push_content_clip(snapshot: &gtk::Snapshot, outline: &Outline, is_resting: bool) {
    let o = outline.clamped();
    if !is_resting {
        snapshot.push_fill(&path(&shape::outline_path(&o)), gsk::FillRule::Winding);
        return;
    }
    let clip = layout::rest_clip(&o);
    let corner = |r: f64| graphene::Size::new(r as f32, r as f32);
    snapshot.push_rounded_clip(&gsk::RoundedRect::new(
        grect(clip.rect),
        corner(clip.top),
        corner(clip.top),
        corner(clip.bottom),
        corner(clip.bottom),
    ));
}
