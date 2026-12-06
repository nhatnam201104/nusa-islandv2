//! Vẽ thanh tab nổi dưới đáy panel (nền chung T6).
//!
//! Vẽ trực tiếp bằng GSK + Pango theo bố cục thuần của [`crate::tabs::TabBar`] để không bị theme
//! GTK (như MacTahoe) ghi đè và không phụ thuộc bộ icon hệ thống.

use gtk::prelude::*;
use gtk::{gdk, graphene, gsk, pango};

use crate::metrics::{View, pt as scale_pt};
use crate::shape::{Outline, Rect, Rgba};
use crate::tabs::{TabBar, TabId};

/// Viên nang nền tối, viền sáng mảnh (đo từ video).
const TABBAR_BACKGROUND: Rgba = Rgba {
    r: 34.0 / 255.0,
    g: 31.0 / 255.0,
    b: 36.0 / 255.0,
    a: 0.86,
};
const TABBAR_BORDER: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.07,
};
const PILL_BACKGROUND: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.14,
};
const ICON_SELECTED: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.96,
};
const ICON_ENABLED: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.72,
};
const ICON_DIM: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.22,
};

const TABBAR_BORDER_WIDTH: f32 = 1.0;
const MIN_VISIBLE_ALPHA: f64 = 0.001;
const ICON_SIZE: f64 = scale_pt(12.0);
const PILL_ICON_PAD_LEFT: f64 = scale_pt(6.5);
const PILL_LABEL_GAP: f64 = scale_pt(4.0);
const PILL_PAD_RIGHT: f64 = scale_pt(6.0);
const LABEL_FONT_PX: f64 = scale_pt(9.5);

fn rgba(c: Rgba) -> gdk::RGBA {
    gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, c.a as f32)
}

fn grect(r: Rect) -> graphene::Rect {
    graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

fn pt(x: f64, y: f64) -> graphene::Point {
    graphene::Point::new(x as f32, y as f32)
}

/// Vẽ thanh tab bám theo đáy `panel` với độ đục `alpha`.
pub fn draw(
    snapshot: &gtk::Snapshot,
    widget: &gtk::Widget,
    tabs: &TabBar,
    active: View,
    panel: &Outline,
    alpha: f64,
) {
    if alpha <= MIN_VISIBLE_ALPHA || !panel.is_drawable() {
        return;
    }
    let bar = tabs.rect(panel);
    let capsule = gsk::RoundedRect::from_rect(grect(bar), (bar.h / 2.0) as f32);
    snapshot.push_opacity(alpha);
    snapshot.push_rounded_clip(&capsule);
    snapshot.append_color(&rgba(TABBAR_BACKGROUND), &grect(bar));
    snapshot.pop();
    snapshot.append_border(
        &capsule,
        &[TABBAR_BORDER_WIDTH; 4],
        &[rgba(TABBAR_BORDER); 4],
    );

    for slot in tabs.slots(active) {
        let sx = bar.x + slot.rect.x;
        let sy = bar.y + slot.rect.y;
        let sw = slot.rect.w;
        let sh = slot.rect.h;
        if slot.selected {
            let pill_rect = Rect {
                x: sx,
                y: sy,
                w: sw,
                h: sh,
            };
            let pill = gsk::RoundedRect::from_rect(grect(pill_rect), (sh / 2.0) as f32);
            snapshot.push_rounded_clip(&pill);
            snapshot.append_color(&rgba(PILL_BACKGROUND), &grect(pill_rect));
            let icon_x = sx + PILL_ICON_PAD_LEFT;
            let icon_y = sy + (sh - ICON_SIZE) / 2.0;
            draw_icon(snapshot, slot.id, icon_x, icon_y, ICON_SIZE, ICON_SELECTED);

            let text_x = icon_x + ICON_SIZE + PILL_LABEL_GAP;
            let text_w = (sx + sw - PILL_PAD_RIGHT - text_x).max(1.0);
            draw_label(snapshot, widget, slot.label, text_x, sy, text_w, sh);
            snapshot.pop();
        } else {
            let color = if slot.enabled { ICON_ENABLED } else { ICON_DIM };
            let icon_x = sx + (sw - ICON_SIZE) / 2.0;
            let icon_y = sy + (sh - ICON_SIZE) / 2.0;
            draw_icon(snapshot, slot.id, icon_x, icon_y, ICON_SIZE, color);
        }
    }
    snapshot.pop();
}

fn draw_label(
    snapshot: &gtk::Snapshot,
    widget: &gtk::Widget,
    text: &str,
    x: f64,
    y: f64,
    max_w: f64,
    box_h: f64,
) {
    let layout = widget.create_pango_layout(Some(text));
    let mut font = pango::FontDescription::from_string("Inter, Cantarell, Sans");
    font.set_weight(pango::Weight::Bold);
    font.set_absolute_size(LABEL_FONT_PX * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout.set_width((max_w * f64::from(pango::SCALE)) as i32);

    let (_, text_h) = layout.pixel_size();
    let ty = y + (box_h - f64::from(text_h)) / 2.0;
    snapshot.save();
    snapshot.translate(&pt(x, ty));
    snapshot.append_layout(&layout, &rgba(ICON_SELECTED));
    snapshot.restore();
}

/// Bộ icon hình học tự thiết kế trên hộp vuông `s × s`, không phụ thuộc icon theme.
fn draw_icon(snapshot: &gtk::Snapshot, tab: TabId, x: f64, y: f64, s: f64, color: Rgba) {
    let rgba_color = rgba(color);
    let stroke = |width: f64| {
        let st = gsk::Stroke::new((s * width) as f32);
        st.set_line_cap(gsk::LineCap::Round);
        st.set_line_join(gsk::LineJoin::Round);
        st
    };
    let px = |u: f64, v: f64| (x + u * s, y + v * s);

    match tab {
        TabId::Home => {
            // Lưới 2×2 ô vuông bo nhẹ.
            let cell = s * 0.34;
            let gap = s * 0.12;
            let x0 = x + (s - (2.0 * cell + gap)) / 2.0;
            let y0 = y + (s - (2.0 * cell + gap)) / 2.0;
            let r = (s * 0.08) as f32;
            for row in 0..2 {
                for col in 0..2 {
                    let rx = x0 + f64::from(col) * (cell + gap);
                    let ry = y0 + f64::from(row) * (cell + gap);
                    let rr = gsk::RoundedRect::from_rect(
                        grect(Rect {
                            x: rx,
                            y: ry,
                            w: cell,
                            h: cell,
                        }),
                        r,
                    );
                    snapshot.push_rounded_clip(&rr);
                    snapshot.append_color(
                        &rgba_color,
                        &grect(Rect {
                            x: rx,
                            y: ry,
                            w: cell,
                            h: cell,
                        }),
                    );
                    snapshot.pop();
                }
            }
        }
        TabId::Music => {
            // Hai nốt nhạc nối thanh ngang.
            let b = gsk::PathBuilder::new();
            b.add_circle(&pt(x + s * 0.25, y + s * 0.76), (s * 0.14) as f32);
            b.add_circle(&pt(x + s * 0.72, y + s * 0.68), (s * 0.14) as f32);
            snapshot.append_fill(&b.to_path(), gsk::FillRule::Winding, &rgba_color);

            let stem = gsk::PathBuilder::new();
            let (x1, y1) = px(0.35, 0.74);
            let (x2, y2) = px(0.35, 0.22);
            let (x3, y3) = px(0.82, 0.15);
            let (x4, y4) = px(0.82, 0.66);
            stem.move_to(x1 as f32, y1 as f32);
            stem.line_to(x2 as f32, y2 as f32);
            stem.line_to(x3 as f32, y3 as f32);
            stem.line_to(x4 as f32, y4 as f32);
            snapshot.append_stroke(&stem.to_path(), &stroke(0.11), &rgba_color);
        }
        TabId::Calendar => {
            // Khung lịch bo góc + thanh ngang đầu + ô chấm ngày.
            let rr = gsk::RoundedRect::from_rect(
                grect(Rect {
                    x: x + s * 0.12,
                    y: y + s * 0.16,
                    w: s * 0.76,
                    h: s * 0.72,
                }),
                (s * 0.14) as f32,
            );
            let frame = gsk::PathBuilder::new();
            frame.add_rounded_rect(&rr);
            let (lx1, ly) = px(0.14, 0.38);
            let (lx2, _) = px(0.86, 0.38);
            frame.move_to(lx1 as f32, ly as f32);
            frame.line_to(lx2 as f32, ly as f32);
            snapshot.append_stroke(&frame.to_path(), &stroke(0.10), &rgba_color);

            let dot = gsk::PathBuilder::new();
            dot.add_circle(&pt(x + s * 0.50, y + s * 0.62), (s * 0.10) as f32);
            snapshot.append_fill(&dot.to_path(), gsk::FillRule::Winding, &rgba_color);
        }
        TabId::Tray => {
            // Khay chữ U ở đáy + mũi tên chỉ xuống ở giữa.
            let tray = gsk::PathBuilder::new();
            let (x0, y0) = px(0.14, 0.56);
            let (x1, y1) = px(0.14, 0.84);
            let (x2, y2) = px(0.86, 0.84);
            let (x3, y3) = px(0.86, 0.56);
            tray.move_to(x0 as f32, y0 as f32);
            tray.line_to(x1 as f32, y1 as f32);
            tray.line_to(x2 as f32, y2 as f32);
            tray.line_to(x3 as f32, y3 as f32);
            let (ax0, ay0) = px(0.50, 0.14);
            let (ax1, ay1) = px(0.50, 0.62);
            tray.move_to(ax0 as f32, ay0 as f32);
            tray.line_to(ax1 as f32, ay1 as f32);
            let (alx, aly) = px(0.32, 0.45);
            let (arx, ary) = px(0.68, 0.45);
            tray.move_to(alx as f32, aly as f32);
            tray.line_to(ax1 as f32, ay1 as f32);
            tray.line_to(arx as f32, ary as f32);
            snapshot.append_stroke(&tray.to_path(), &stroke(0.11), &rgba_color);
        }
        TabId::Prompter => {
            // Ba dòng văn bản ngang, dòng cuối ngắn hơn.
            let lines = gsk::PathBuilder::new();
            for (y_ratio, x_end) in [(0.24, 0.86), (0.50, 0.86), (0.76, 0.60)] {
                let (lx0, ly) = px(0.14, y_ratio);
                let (lx1, _) = px(x_end, y_ratio);
                lines.move_to(lx0 as f32, ly as f32);
                lines.line_to(lx1 as f32, ly as f32);
            }
            snapshot.append_stroke(&lines.to_path(), &stroke(0.12), &rgba_color);
        }
        TabId::Ai => {
            // Ngôi sao 4 cánh cong + đốm sáng nhỏ góc trên phải.
            let (cx, cy, r) = (x + s * 0.45, y + s * 0.55, s * 0.40);
            let star = gsk::PathBuilder::new();
            star.move_to(cx as f32, (cy - r) as f32);
            star.quad_to(cx as f32, cy as f32, (cx + r) as f32, cy as f32);
            star.quad_to(cx as f32, cy as f32, cx as f32, (cy + r) as f32);
            star.quad_to(cx as f32, cy as f32, (cx - r) as f32, cy as f32);
            star.quad_to(cx as f32, cy as f32, cx as f32, (cy - r) as f32);
            star.close();
            star.add_circle(&pt(x + s * 0.82, y + s * 0.20), (s * 0.09) as f32);
            snapshot.append_fill(&star.to_path(), gsk::FillRule::Winding, &rgba_color);
        }
        TabId::Files => {
            // Bảng kẹp giấy (Clipboard).
            let clip_rr = gsk::RoundedRect::from_rect(
                grect(Rect {
                    x: x + s * 0.33,
                    y: y + s * 0.11,
                    w: s * 0.34,
                    h: s * 0.14,
                }),
                (s * 0.07) as f32,
            );
            let clip = gsk::PathBuilder::new();
            clip.add_rounded_rect(&clip_rr);
            snapshot.append_fill(&clip.to_path(), gsk::FillRule::Winding, &rgba_color);

            let board_rr = gsk::RoundedRect::from_rect(
                grect(Rect {
                    x: x + s * 0.18,
                    y: y + s * 0.18,
                    w: s * 0.64,
                    h: s * 0.72,
                }),
                (s * 0.12) as f32,
            );
            let board = gsk::PathBuilder::new();
            board.add_rounded_rect(&board_rr);
            for (y_ratio, x_end) in [(0.48, 0.67), (0.67, 0.57)] {
                let (lx0, ly) = px(0.33, y_ratio);
                let (lx1, _) = px(x_end, y_ratio);
                board.move_to(lx0 as f32, ly as f32);
                board.line_to(lx1 as f32, ly as f32);
            }
            snapshot.append_stroke(&board.to_path(), &stroke(0.10), &rgba_color);
        }
        TabId::Notifications => {
            // Chuông thông báo: vòm chuông, vành đáy ngang và quả lắc tròn phía dưới.
            let bell = gsk::PathBuilder::new();
            let (sx0, sy0) = px(0.50, 0.11);
            let (sx1, sy1) = px(0.50, 0.17);
            bell.move_to(sx0 as f32, sy0 as f32);
            bell.line_to(sx1 as f32, sy1 as f32);

            let (bx0, by0) = px(0.24, 0.68);
            let (bx1, _) = px(0.76, 0.68);
            let (lx, ly) = px(0.27, 0.44);
            let (tx, ty) = px(0.50, 0.17);
            let (rx, ry) = px(0.73, 0.44);
            let (clx, cly) = px(0.27, 0.17);
            let (crx, cry) = px(0.73, 0.17);
            bell.move_to(bx0 as f32, by0 as f32);
            bell.line_to(lx as f32, ly as f32);
            bell.quad_to(clx as f32, cly as f32, tx as f32, ty as f32);
            bell.quad_to(crx as f32, cry as f32, rx as f32, ry as f32);
            bell.line_to(bx1 as f32, by0 as f32);

            let (rim0, rim_y) = px(0.14, 0.68);
            let (rim1, _) = px(0.86, 0.68);
            bell.move_to(rim0 as f32, rim_y as f32);
            bell.line_to(rim1 as f32, rim_y as f32);
            snapshot.append_stroke(&bell.to_path(), &stroke(0.10), &rgba_color);

            let clapper = gsk::PathBuilder::new();
            clapper.add_circle(&pt(x + s * 0.50, y + s * 0.83), (s * 0.09) as f32);
            snapshot.append_fill(&clapper.to_path(), gsk::FillRule::Winding, &rgba_color);
        }
        #[cfg(debug_assertions)]
        TabId::Demo => {
            // Lục giác rỗng cho tab thử nghiệm (chỉ bản debug).
            let hex = gsk::PathBuilder::new();
            let (cx, cy, r) = (x + s * 0.50, y + s * 0.50, s * 0.38);
            for i in 0..6 {
                let angle = std::f64::consts::TAU * f64::from(i) / 6.0 - std::f64::consts::FRAC_PI_2;
                let px = (cx + r * angle.cos()) as f32;
                let py = (cy + r * angle.sin()) as f32;
                if i == 0 {
                    hex.move_to(px, py);
                } else {
                    hex.line_to(px, py);
                }
            }
            hex.close();
            snapshot.append_stroke(&hex.to_path(), &stroke(0.11), &rgba_color);
        }
    }
}
