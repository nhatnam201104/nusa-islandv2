//! Ô `HomeSlot::Timer` trên màn Home (`322 × 183 px` @ 1,25×, Mốc 6a).
//!
//! Bố cục theo `spikes/notch-window/extension/nook/views/home.py::_timer` và `art.py::ruler()`:
//! - Chip chế độ `"Tập trung"` / `"Nghỉ"`
//! - Đồng hồ `mm:ss` (`t30 w7 orange`)
//! - Thước `GskCanvas` kéo/click chọn phút (`5..=60` Tập trung, `1..=30` Nghỉ) khi chưa chạy
//! - Nút `"Bắt đầu"` / `"Tạm dừng"` / `"Tiếp tục"`, nút Đặt lại (`view-refresh-symbolic`) và
//!   nút Chuông (`audio-volume-high-symbolic` / `audio-volume-muted-symbolic`).
//! - 0 timer tự tạo trong tầng view; mọi nhịp 1 Hz khi chạy do `Calendar` điều phối.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gsk};

use super::super::protocol::{TimerAction, TimerMode, TimerPhase};
use super::super::timer::{PomodoroTimer, format_mm_ss};
use super::super::{Calendar, TimerViewSnapshot};
use super::{
    CSS_ROOT, GskCanvas, ensure_css, grect, make_box, make_label, place, place_center, place_text,
    rgba, rounded_rect,
};
use crate::feature::HomeSlot;
use crate::layout;
use crate::metrics::{pt, pt_f32, pt_i32};

const RULER_X: f64 = pt(18.0);
const RULER_Y: f64 = pt(74.0);
const RULER_W: f64 = pt(222.0);
const RULER_H: f64 = pt(21.0);
const RULER_PAD_X: f64 = pt(6.0);

const LANDMARKS_FOCUS: &[u16] = &[5, 15, 25, 35, 45, 60];
const LANDMARKS_BREAK: &[u16] = &[1, 5, 10, 15, 20, 25, 30];

/// Quy đổi toạ độ ngang `x` trên thước `GskCanvas` sang số phút đã kẹp biên `[min, max]`.
pub(super) fn minutes_from_ruler_x(x: f64, width: f64, min_m: u16, max_m: u16) -> u16 {
    if !x.is_finite() || !width.is_finite() || width <= 2.0 * RULER_PAD_X || max_m <= min_m {
        return min_m;
    }
    let usable = width - 2.0 * RULER_PAD_X;
    let ratio = ((x - RULER_PAD_X) / usable).clamp(0.0, 1.0);
    let span = f64::from(max_m - min_m);
    let picked = (f64::from(min_m) + ratio * span).round() as u16;
    picked.clamp(min_m, max_m)
}

fn ruler_x_for_minute(minute: u16, width: f64, min_m: u16, max_m: u16) -> f64 {
    if max_m <= min_m {
        return width / 2.0;
    }
    let usable = (width - 2.0 * RULER_PAD_X).max(1.0);
    let ratio = f64::from(minute.clamp(min_m, max_m) - min_m) / f64::from(max_m - min_m);
    RULER_PAD_X + ratio * usable
}

pub(super) fn build(calendar: &Calendar) -> gtk::Widget {
    let size = layout::home_slot_size(HomeSlot::Timer);
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    // Chip chế độ "Tập trung" & "Nghỉ" (y >= pt(33.0), tránh dải kéo Home).
    let focus_chip = make_box(&["chip-orange"]);
    focus_chip.set_cursor_from_name(Some("pointer"));
    let focus_lbl = make_label("Tập trung", &["t12", "w6", "orange"], 0.5, false);
    focus_lbl.set_hexpand(true);
    focus_lbl.set_vexpand(true);
    focus_chip.append(&focus_lbl);
    place(
        &fixed,
        &focus_chip,
        pt(23.0),
        pt(33.0),
        Some(pt(62.0)),
        Some(pt(22.0)),
    );
    let cal_focus = calendar.clone();
    let focus_click = gtk::GestureClick::new();
    focus_click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        cal_focus.set_timer_mode(TimerMode::Focus);
    });
    focus_chip.add_controller(focus_click);

    let break_chip = make_box(&["chip"]);
    break_chip.set_cursor_from_name(Some("pointer"));
    let break_lbl = make_label("Nghỉ", &["t12", "w6", "dim"], 0.5, false);
    break_lbl.set_hexpand(true);
    break_lbl.set_vexpand(true);
    break_chip.append(&break_lbl);
    place(
        &fixed,
        &break_chip,
        pt(90.0),
        pt(33.0),
        Some(pt(54.0)),
        Some(pt(22.0)),
    );
    let cal_break = calendar.clone();
    let break_click = gtk::GestureClick::new();
    break_click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        cal_break.set_timer_mode(TimerMode::Break);
    });
    break_chip.add_controller(break_click);

    // Đồng hồ đếm ngược mm:ss.
    let clock_lbl = make_label("25:00", &["t30", "w7", "orange", "tight"], 1.0, false);
    clock_lbl.set_can_target(false);
    place_text(&fixed, &clock_lbl, pt(150.0), pt(40.0), pt(94.0), pt(34.0));

    // Nhãn mốc phút phía trên thước (cập nhật động theo chế độ Focus / Break).
    let landmark_box = gtk::Fixed::new();
    landmark_box.set_can_target(false);
    place(
        &fixed,
        &landmark_box,
        RULER_X,
        pt(60.0),
        Some(RULER_W),
        Some(pt(14.0)),
    );

    // Thước GskCanvas chọn phút.
    let ruler_canvas = GskCanvas::new(RULER_W.round() as i32, RULER_H.round() as i32, |_, _, _| {});
    place(
        &fixed,
        &ruler_canvas,
        RULER_X,
        RULER_Y,
        Some(RULER_W),
        Some(RULER_H),
    );

    let ruler_state = Rc::new(Cell::new((TimerPhase::Idle, TimerMode::Focus)));
    let drag_start_x = Rc::new(Cell::new(0.0));
    let ruler_drag = gtk::GestureDrag::new();
    ruler_drag.set_button(gdk::BUTTON_PRIMARY);
    {
        let st = Rc::clone(&ruler_state);
        let sx = Rc::clone(&drag_start_x);
        let cal = calendar.clone();
        ruler_drag.connect_drag_begin(move |g, x, _| {
            let (phase, mode) = st.get();
            if phase != TimerPhase::Idle {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            sx.set(x);
            let (min_b, max_b) = PomodoroTimer::minute_bounds(mode);
            let picked = minutes_from_ruler_x(x, RULER_W, min_b, max_b);
            cal.set_timer_minutes(picked);
        });
    }
    {
        let st = Rc::clone(&ruler_state);
        let sx = Rc::clone(&drag_start_x);
        let cal = calendar.clone();
        ruler_drag.connect_drag_update(move |_, dx, _| {
            let (phase, mode) = st.get();
            if phase != TimerPhase::Idle {
                return;
            }
            let (min_b, max_b) = PomodoroTimer::minute_bounds(mode);
            let picked = minutes_from_ruler_x(sx.get() + dx, RULER_W, min_b, max_b);
            cal.set_timer_minutes(picked);
        });
    }
    ruler_canvas.add_controller(ruler_drag);

    // Nút hành động chính: "Bắt đầu" / "Tạm dừng" / "Tiếp tục".
    let primary_chip = make_box(&["chip-orange"]);
    primary_chip.set_cursor_from_name(Some("pointer"));
    let primary_lbl = make_label("Bắt đầu", &["t14", "w6", "orange"], 0.5, false);
    primary_lbl.set_hexpand(true);
    primary_lbl.set_vexpand(true);
    primary_chip.append(&primary_lbl);
    place(
        &fixed,
        &primary_chip,
        pt(25.0),
        pt(105.0),
        Some(pt(94.0)),
        Some(pt(29.0)),
    );
    let current_phase = Rc::new(Cell::new(TimerPhase::Idle));
    {
        let phase_cell = Rc::clone(&current_phase);
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let action = match phase_cell.get() {
                TimerPhase::Idle => TimerAction::Start,
                TimerPhase::Running => TimerAction::Pause,
                TimerPhase::Paused => TimerAction::Resume,
            };
            cal.send_timer_cmd(action);
        });
        primary_chip.add_controller(click);
    }

    // Nút Đặt lại (view-refresh-symbolic).
    let reset_chip = make_box(&["chip"]);
    let reset_icon = gtk::Image::from_icon_name("view-refresh-symbolic");
    reset_icon.set_pixel_size(pt_i32(14.0));
    reset_icon.set_hexpand(true);
    reset_icon.set_vexpand(true);
    reset_icon.set_halign(gtk::Align::Center);
    reset_icon.set_valign(gtk::Align::Center);
    reset_chip.append(&reset_icon);
    place_center(&fixed, &reset_chip, pt(142.0), pt(119.5), pt(30.0), pt(30.0));
    {
        let phase_cell = Rc::clone(&current_phase);
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            if phase_cell.get() != TimerPhase::Idle {
                g.set_state(gtk::EventSequenceState::Claimed);
                cal.send_timer_cmd(TimerAction::Reset);
            }
        });
        reset_chip.add_controller(click);
    }

    // Nút Chuông âm thanh (audio-volume-high-symbolic / audio-volume-muted-symbolic).
    let bell_chip = make_box(&["chip-orange"]);
    bell_chip.set_cursor_from_name(Some("pointer"));
    let bell_icon = gtk::Image::from_icon_name("audio-volume-high-symbolic");
    bell_icon.set_pixel_size(pt_i32(14.0));
    bell_icon.add_css_class("orange");
    bell_icon.set_hexpand(true);
    bell_icon.set_vexpand(true);
    bell_icon.set_halign(gtk::Align::Center);
    bell_icon.set_valign(gtk::Align::Center);
    bell_chip.append(&bell_icon);
    place_center(&fixed, &bell_chip, pt(182.0), pt(119.5), pt(30.0), pt(30.0));
    {
        let cal = calendar.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            cal.toggle_timer_sound();
        });
        bell_chip.add_controller(click);
    }

    let rendered_mode_min = Rc::new(Cell::new(None::<(TimerMode, u16, TimerPhase)>));

    let render = {
        let focus_chip = focus_chip.clone();
        let focus_lbl = focus_lbl.clone();
        let break_chip = break_chip.clone();
        let break_lbl = break_lbl.clone();
        let clock_lbl = clock_lbl.clone();
        let landmark_box = landmark_box.clone();
        let ruler_canvas = ruler_canvas.clone();
        let primary_lbl = primary_lbl.clone();
        let reset_chip = reset_chip.clone();
        let bell_chip = bell_chip.clone();
        let bell_icon = bell_icon.clone();
        let current_phase = Rc::clone(&current_phase);
        let ruler_state = Rc::clone(&ruler_state);
        let rendered_mode_min = Rc::clone(&rendered_mode_min);
        move |snap: &TimerViewSnapshot| {
            current_phase.set(snap.phase);
            ruler_state.set((snap.phase, snap.mode));

            let is_focus = snap.mode == TimerMode::Focus;
            set_chip_active(&focus_chip, &focus_lbl, is_focus);
            set_chip_active(&break_chip, &break_lbl, !is_focus);

            clock_lbl.set_text(&format_mm_ss(snap.remaining_ms));

            primary_lbl.set_text(match snap.phase {
                TimerPhase::Idle => "Bắt đầu",
                TimerPhase::Running => "Tạm dừng",
                TimerPhase::Paused => "Tiếp tục",
            });

            if snap.phase == TimerPhase::Idle {
                reset_chip.add_css_class("disabled");
                reset_chip.set_cursor_from_name(None);
                ruler_canvas.set_cursor_from_name(Some("pointer"));
            } else {
                reset_chip.remove_css_class("disabled");
                reset_chip.set_cursor_from_name(Some("pointer"));
                ruler_canvas.set_cursor_from_name(None);
            }

            if snap.sound {
                bell_chip.remove_css_class("chip");
                bell_chip.add_css_class("chip-orange");
                bell_icon.set_icon_name(Some("audio-volume-high-symbolic"));
                bell_icon.remove_css_class("dim");
                bell_icon.add_css_class("orange");
            } else {
                bell_chip.remove_css_class("chip-orange");
                bell_chip.add_css_class("chip");
                bell_icon.set_icon_name(Some("audio-volume-muted-symbolic"));
                bell_icon.remove_css_class("orange");
                bell_icon.add_css_class("dim");
            }

            let selected_min = match snap.mode {
                TimerMode::Focus => snap.focus_min,
                TimerMode::Break => snap.break_min,
            };
            let key = (snap.mode, selected_min, snap.phase);
            if rendered_mode_min.get() != Some(key) {
                rendered_mode_min.set(Some(key));
                rebuild_landmarks(&landmark_box, snap.mode, selected_min);
                let idle = snap.phase == TimerPhase::Idle;
                let mode = snap.mode;
                ruler_canvas.set_draw(move |snapshot, w, h| {
                    draw_ruler(snapshot, w, h, mode, selected_min, idle);
                });
            }
        }
    };

    render(&calendar.timer_snapshot());

    let fixed_weak = fixed.downgrade();
    calendar.on_timer_change(move |snap| {
        if fixed_weak.upgrade().is_none() {
            return;
        }
        render(snap);
    });

    fixed.upcast()
}

fn set_chip_active(chip: &gtk::Box, lbl: &gtk::Label, active: bool) {
    if active {
        chip.remove_css_class("chip");
        chip.add_css_class("chip-orange");
        lbl.remove_css_class("dim");
        lbl.add_css_class("orange");
    } else {
        chip.remove_css_class("chip-orange");
        chip.add_css_class("chip");
        lbl.remove_css_class("orange");
        lbl.add_css_class("dim");
    }
}

fn rebuild_landmarks(container: &gtk::Fixed, mode: TimerMode, selected: u16) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    let (min_b, max_b) = PomodoroTimer::minute_bounds(mode);
    let marks = match mode {
        TimerMode::Focus => LANDMARKS_FOCUS,
        TimerMode::Break => LANDMARKS_BREAK,
    };
    let w_lbl = pt(20.0);
    let h_lbl = pt(13.0);
    for &m in marks {
        let cx = ruler_x_for_minute(m, RULER_W, min_b, max_b);
        let dist = m.abs_diff(selected);
        let classes: &[&str] = if dist <= 2 {
            &["t10", "w7"]
        } else if dist <= 10 {
            &["t10", "w6", "orange"]
        } else {
            &["t10", "w6", "faint"]
        };
        let lbl = make_label(&m.to_string(), classes, 0.5, false);
        lbl.set_size_request(w_lbl.round() as i32, h_lbl.round() as i32);
        container.put(&lbl, cx - w_lbl / 2.0, 0.0);
    }
}

fn draw_ruler(
    snapshot: &gtk::Snapshot,
    w: f64,
    h: f64,
    mode: TimerMode,
    selected: u16,
    idle: bool,
) {
    let (min_b, max_b) = PomodoroTimer::minute_bounds(mode);
    let tick_h = (h - pt(7.0)).max(4.0);
    let accent = if idle {
        rgba(1.0, 0.62, 0.11, 1.0)
    } else {
        rgba(1.0, 0.62, 0.11, 0.45)
    };

    for m in min_b..=max_b {
        let x = ruler_x_for_minute(m, w, min_b, max_b);
        if m == selected {
            let tw = pt(2.0);
            let rr = rounded_rect(x - tw / 2.0, 0.0, tw, tick_h, tw / 2.0);
            snapshot.push_rounded_clip(&rr);
            snapshot.append_color(
                &rgba(1.0, 1.0, 1.0, if idle { 1.0 } else { 0.65 }),
                &grect(x - tw / 2.0, 0.0, tw, tick_h),
            );
            snapshot.pop();
            continue;
        }
        let dist = f64::from(m.abs_diff(selected));
        let alpha = (0.72 - dist * 0.025).max(0.16) as f32;
        let th = tick_h * if m % 5 == 0 { 0.90 } else { 0.65 };
        let tw = pt(1.2);
        let ty = (tick_h - th) / 2.0;
        let rr = rounded_rect(x - tw / 2.0, ty, tw, th, tw / 2.0);
        snapshot.push_rounded_clip(&rr);
        snapshot.append_color(
            &rgba(1.0, 0.62, 0.11, if idle { alpha } else { alpha * 0.45 }),
            &grect(x - tw / 2.0, ty, tw, th),
        );
        snapshot.pop();
    }

    // Tam giác chỉ báo bên dưới vạch đang chọn (theo art.py::ruler).
    let cx = ruler_x_for_minute(selected, w, min_b, max_b) as f32;
    let tri = gsk::PathBuilder::new();
    let tip_y = (h - pt(6.0)) as f32;
    let base_y = h as f32;
    let half_base = pt_f32(4.0);
    tri.move_to(cx, tip_y);
    tri.line_to(cx + half_base, base_y);
    tri.line_to(cx - half_base, base_y);
    tri.close();
    snapshot.append_fill(&tri.to_path(), gsk::FillRule::Winding, &accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_from_ruler_x_maps_endpoints_and_clamps() {
        assert_eq!(minutes_from_ruler_x(0.0, RULER_W, 5, 60), 5);
        assert_eq!(minutes_from_ruler_x(RULER_W, RULER_W, 5, 60), 60);
        assert_eq!(minutes_from_ruler_x(RULER_W / 2.0, RULER_W, 5, 60), 33);
        assert_eq!(minutes_from_ruler_x(-20.0, RULER_W, 1, 30), 1);
        assert_eq!(minutes_from_ruler_x(500.0, RULER_W, 1, 30), 30);
    }
}
