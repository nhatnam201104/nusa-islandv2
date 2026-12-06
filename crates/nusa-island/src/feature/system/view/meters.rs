//! Ô `HomeSlot::Meters` (CPU & RAM) trên màn Home (`213 × 183` @ 1,25×, Mốc 3 T6).

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gsk};

use super::{CSS_ROOT, GskCanvas, grect, install_css, make_box, make_label, place, place_text, pt, rgba, rounded_rect};
use crate::feature::HomeSlot;
use crate::feature::system::{CPU_SAMPLES, MetersSnapshot, RAM_SAMPLES, SystemHandle};
use crate::layout;
use crate::metrics::{pt as scale_pt, pt_f32};

const CARD_Y: f64 = scale_pt(27.5);
const CARD_W: f64 = scale_pt(71.0);
const CARD_H: f64 = scale_pt(106.0);
const CPU_CARD_X: f64 = scale_pt(10.0);
const RAM_CARD_X: f64 = scale_pt(89.0);

const GLYPH_SIZE: f64 = scale_pt(13.0);
const GLYPH_DX: f64 = scale_pt(9.0);
const GLYPH_Y: f64 = scale_pt(37.5);
const VALUE_DX: f64 = scale_pt(22.0);
const VALUE_CY: f64 = scale_pt(44.0);
const VALUE_W: f64 = scale_pt(41.0);
const VALUE_H: f64 = scale_pt(18.0);
const DIVIDER_DX: f64 = scale_pt(8.0);
const DIVIDER_Y: f64 = scale_pt(58.0);
const DIVIDER_W: f64 = scale_pt(55.0);

const CPU_CHART_X: f64 = scale_pt(40.0);
const CPU_CHART_Y: f64 = scale_pt(86.0);
const CPU_CHART_W: f64 = scale_pt(34.0);
const CPU_CHART_H: f64 = scale_pt(34.0);

const RAM_CHART_X: f64 = scale_pt(123.0);
const RAM_CHART_Y: f64 = scale_pt(72.0);
const RAM_CHART_W: f64 = scale_pt(30.0);
const RAM_CHART_H: f64 = scale_pt(52.0);

const CPU_RGB: (f32, f32, f32) = (0.24, 0.86, 0.52); // #3ddc84
const RAM_RGB: (f32, f32, f32) = (0.95, 0.72, 0.29); // #f2b84b

pub(super) fn build(handle: SystemHandle) -> gtk::Widget {
    let size = layout::home_slot_size(HomeSlot::Meters);
    let fixed = gtk::Fixed::new();
    fixed.add_css_class(CSS_ROOT);
    fixed.set_size_request(size.width as i32, size.height as i32);
    install_css(&fixed);

    // Thẻ CPU
    place(
        &fixed,
        &make_box(&["meter"]),
        CPU_CARD_X,
        CARD_Y,
        Some(CARD_W),
        Some(CARD_H),
    );
    let cpu_glyph = GskCanvas::new(GLYPH_SIZE as i32, GLYPH_SIZE as i32, draw_cpu_glyph);
    cpu_glyph.set_can_target(false);
    place(
        &fixed,
        &cpu_glyph,
        CPU_CARD_X + GLYPH_DX,
        GLYPH_Y,
        Some(GLYPH_SIZE),
        Some(GLYPH_SIZE),
    );
    let cpu_lbl = make_label("0%", &["t15", "w7", "green"], 1.0, false);
    place_text(
        &fixed,
        &cpu_lbl,
        CPU_CARD_X + VALUE_DX,
        VALUE_CY,
        VALUE_W,
        VALUE_H,
    );
    place(
        &fixed,
        &make_box(&["divider"]),
        CPU_CARD_X + DIVIDER_DX,
        DIVIDER_Y,
        Some(DIVIDER_W),
        Some(1.0),
    );
    let cpu_chart = GskCanvas::new(CPU_CHART_W as i32, CPU_CHART_H as i32, |_, _, _| {});
    cpu_chart.set_can_target(false);
    place(
        &fixed,
        &cpu_chart,
        CPU_CHART_X,
        CPU_CHART_Y,
        Some(CPU_CHART_W),
        Some(CPU_CHART_H),
    );

    // Thẻ RAM
    place(
        &fixed,
        &make_box(&["meter"]),
        RAM_CARD_X,
        CARD_Y,
        Some(CARD_W),
        Some(CARD_H),
    );
    let ram_glyph = GskCanvas::new(GLYPH_SIZE as i32, GLYPH_SIZE as i32, draw_ram_glyph);
    ram_glyph.set_can_target(false);
    place(
        &fixed,
        &ram_glyph,
        RAM_CARD_X + GLYPH_DX,
        GLYPH_Y,
        Some(GLYPH_SIZE),
        Some(GLYPH_SIZE),
    );
    let ram_lbl = make_label("0%", &["t15", "w7", "amber"], 1.0, false);
    place_text(
        &fixed,
        &ram_lbl,
        RAM_CARD_X + VALUE_DX,
        VALUE_CY,
        VALUE_W,
        VALUE_H,
    );
    place(
        &fixed,
        &make_box(&["divider"]),
        RAM_CARD_X + DIVIDER_DX,
        DIVIDER_Y,
        Some(DIVIDER_W),
        Some(1.0),
    );
    let ram_chart = GskCanvas::new(RAM_CHART_W as i32, RAM_CHART_H as i32, |_, _, _| {});
    ram_chart.set_can_target(false);
    place(
        &fixed,
        &ram_chart,
        RAM_CHART_X,
        RAM_CHART_Y,
        Some(RAM_CHART_W),
        Some(RAM_CHART_H),
    );

    apply_snapshot(
        &handle.current_meters(),
        &cpu_lbl,
        &cpu_chart,
        &ram_lbl,
        &ram_chart,
    );

    let cpu_lbl_w = cpu_lbl.downgrade();
    let cpu_chart_w = cpu_chart.downgrade();
    let ram_lbl_w = ram_lbl.downgrade();
    let ram_chart_w = ram_chart.downgrade();
    handle.subscribe_meters(Rc::new(move |snap| {
        let (Some(cl), Some(cc), Some(rl), Some(rc)) = (
            cpu_lbl_w.upgrade(),
            cpu_chart_w.upgrade(),
            ram_lbl_w.upgrade(),
            ram_chart_w.upgrade(),
        ) else {
            return;
        };
        apply_snapshot(snap, &cl, &cc, &rl, &rc);
    }));

    fixed.upcast()
}

fn apply_snapshot(
    snap: &MetersSnapshot,
    cpu_lbl: &gtk::Label,
    cpu_chart: &GskCanvas,
    ram_lbl: &gtk::Label,
    ram_chart: &GskCanvas,
) {
    cpu_lbl.set_text(&format!("{}%", snap.cpu_pct));
    ram_lbl.set_text(&format!("{}%", snap.ram_pct));

    let cpu_samples = pad_samples(&snap.cpu_samples, CPU_SAMPLES);
    cpu_chart.set_draw(move |snapshot, w, h| {
        draw_sparkline(snapshot, w, h, &cpu_samples, CPU_RGB, false);
    });

    let ram_samples = pad_samples(&snap.ram_samples, RAM_SAMPLES);
    ram_chart.set_draw(move |snapshot, w, h| {
        draw_sparkline(snapshot, w, h, &ram_samples, RAM_RGB, true);
    });
}

fn pad_samples(samples: &[f64], target_len: usize) -> Vec<f64> {
    let min_len = target_len.max(2);
    if samples.len() >= min_len {
        return samples.to_vec();
    }
    let mut out = vec![0.0; min_len - samples.len()];
    out.extend_from_slice(samples);
    out
}

fn draw_sparkline(
    snapshot: &gtk::Snapshot,
    w: f64,
    h: f64,
    samples: &[f64],
    rgb: (f32, f32, f32),
    area: bool,
) {
    if samples.len() < 2 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let step = w / (samples.len() - 1) as f64;
    let pts: Vec<(f64, f64)> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| (i as f64 * step, h - s.clamp(0.0, 1.0) * h))
        .collect();

    if area {
        let top = pts.iter().map(|p| p.1).fold(h, f64::min);
        if h - top > 0.0 {
            let b = gsk::PathBuilder::new();
            b.move_to(0.0, h as f32);
            for &(px, py) in &pts {
                b.line_to(px as f32, py as f32);
            }
            b.line_to(w as f32, h as f32);
            b.close();
            snapshot.push_fill(&b.to_path(), gsk::FillRule::Winding);
            let stops = [
                gsk::ColorStop::new(0.0, rgba(rgb.0, rgb.1, rgb.2, 0.30)),
                gsk::ColorStop::new(1.0, rgba(rgb.0, rgb.1, rgb.2, 0.05)),
            ];
            snapshot.append_linear_gradient(
                &grect(0.0, top, w, h - top),
                &pt(0.0, top),
                &pt(0.0, h),
                &stops,
            );
            snapshot.pop();
        }
    }

    let line = gsk::PathBuilder::new();
    line.move_to(pts[0].0 as f32, pts[0].1 as f32);
    for &(px, py) in &pts[1..] {
        line.line_to(px as f32, py as f32);
    }
    let st = gsk::Stroke::new(pt_f32(1.4));
    st.set_line_join(gsk::LineJoin::Round);
    st.set_line_cap(gsk::LineCap::Round);
    snapshot.append_stroke(&line.to_path(), &st, &rgba(rgb.0, rgb.1, rgb.2, 1.0));
}

fn draw_cpu_glyph(snapshot: &gtk::Snapshot, w: f64, h: f64) {
    let c: gdk::RGBA = rgba(1.0, 1.0, 1.0, 0.8);
    let s = w.min(h);
    let st_body = gsk::Stroke::new(pt_f32(1.2));
    st_body.set_line_join(gsk::LineJoin::Round);
    st_body.set_line_cap(gsk::LineCap::Round);

    let body = gsk::PathBuilder::new();
    body.add_rounded_rect(&rounded_rect(s * 0.2, s * 0.2, s * 0.6, s * 0.6, scale_pt(2.0)));
    snapshot.append_stroke(&body.to_path(), &st_body, &c);

    let core = rounded_rect(s * 0.38, s * 0.38, s * 0.24, s * 0.24, scale_pt(1.0));
    snapshot.push_rounded_clip(&core);
    snapshot.append_color(&c, &grect(s * 0.38, s * 0.38, s * 0.24, s * 0.24));
    snapshot.pop();

    let st_pin = gsk::Stroke::new(pt_f32(1.0));
    st_pin.set_line_cap(gsk::LineCap::Round);
    let pins = gsk::PathBuilder::new();
    for t in [0.35, 0.5, 0.65] {
        for (x0, y0, x1, y1) in [
            (t, 0.05, t, 0.2),
            (t, 0.8, t, 0.95),
            (0.05, t, 0.2, t),
            (0.8, t, 0.95, t),
        ] {
            pins.move_to((s * x0) as f32, (s * y0) as f32);
            pins.line_to((s * x1) as f32, (s * y1) as f32);
        }
    }
    snapshot.append_stroke(&pins.to_path(), &st_pin, &c);
}

fn draw_ram_glyph(snapshot: &gtk::Snapshot, w: f64, h: f64) {
    let c = rgba(1.0, 1.0, 1.0, 0.8);
    let st = gsk::Stroke::new(pt_f32(1.2));
    st.set_line_join(gsk::LineJoin::Round);
    st.set_line_cap(gsk::LineCap::Round);

    let b = gsk::PathBuilder::new();
    b.add_rounded_rect(&rounded_rect(1.0, h * 0.25, w - 2.0, h * 0.5, scale_pt(2.5)));
    snapshot.append_stroke(&b.to_path(), &st, &c);
}
