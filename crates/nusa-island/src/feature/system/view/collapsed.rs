//! Thanh OSD thu gọn `390 × 43` @ 1,25× cho feature `system` (Mốc 3, T5).
//!
//! Bố cục ngang: `[icon 20×20] [thanh mức hoặc nhãn trạng thái (hexpand)] [%]`.
//! Không tạo timer hay tick callback; chỉ cập nhật khi `subscribe_osd` phát tín hiệu.

use std::rc::Rc;

use gtk::prelude::*;

use super::{CSS_ROOT, GskCanvas, install_css, make_label, rgba, rounded_rect, grect};
use crate::feature::system::{OsdDisplay, OsdKind, SystemHandle};
use crate::metrics::{OSD_COLLAPSED_WIDTH, pt_i32};

const OSD_ICON_SIZE: i32 = pt_i32(16.0);
const OSD_SPACING: i32 = pt_i32(10.0);
const BAR_HEIGHT: i32 = pt_i32(6.0);

pub(super) fn build(handle: SystemHandle) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, OSD_SPACING);
    root.add_css_class(CSS_ROOT);
    root.add_css_class("osd-bar");
    root.set_size_request(OSD_COLLAPSED_WIDTH as i32, -1);
    install_css(&root);

    let icon = gtk::Image::from_icon_name("audio-volume-medium-symbolic");
    icon.set_pixel_size(OSD_ICON_SIZE);
    icon.set_valign(gtk::Align::Center);

    let center_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    center_box.set_hexpand(true);
    center_box.set_valign(gtk::Align::Center);

    let level_bar = GskCanvas::new(40, BAR_HEIGHT, |snapshot, w, h| {
        draw_level_bar(snapshot, w, h, 0.0, false);
    });
    level_bar.set_hexpand(true);
    level_bar.set_valign(gtk::Align::Center);
    level_bar.set_can_target(false);

    let status_lbl = make_label("", &["t12", "w6"], 0.0, true);
    status_lbl.set_hexpand(true);
    status_lbl.set_valign(gtk::Align::Center);
    status_lbl.set_visible(false);

    center_box.append(&level_bar);
    center_box.append(&status_lbl);

    let right_lbl = make_label("", &["t12", "w6"], 1.0, false);
    right_lbl.set_valign(gtk::Align::Center);

    root.append(&icon);
    root.append(&center_box);
    root.append(&right_lbl);

    if let Some(current) = handle.current_osd() {
        apply_osd(&current, &icon, &level_bar, &status_lbl, &right_lbl);
    }

    let icon_w = icon.downgrade();
    let bar_w = level_bar.downgrade();
    let status_w = status_lbl.downgrade();
    let right_w = right_lbl.downgrade();
    handle.subscribe_osd(Rc::new(move |display| {
        let (Some(ic), Some(bar), Some(st), Some(rt)) = (
            icon_w.upgrade(),
            bar_w.upgrade(),
            status_w.upgrade(),
            right_w.upgrade(),
        ) else {
            return;
        };
        apply_osd(display, &ic, &bar, &st, &rt);
    }));

    root.upcast()
}

fn apply_osd(
    display: &OsdDisplay,
    icon: &gtk::Image,
    level_bar: &GskCanvas,
    status_lbl: &gtk::Label,
    right_lbl: &gtk::Label,
) {
    let icon_name = resolve_icon_name(display);
    icon.set_icon_name(Some(icon_name));

    let is_dim_icon = matches!(
        display,
        OsdDisplay::Level { muted: true, .. }
            | OsdDisplay::Bluetooth {
                connected: false,
                ..
            }
    );
    if is_dim_icon {
        icon.add_css_class("dim");
    } else {
        icon.remove_css_class("dim");
    }

    match display {
        OsdDisplay::Level { level, muted, .. } => {
            let ratio = level.clamp(0.0, 1.0);
            let is_muted = *muted;
            level_bar.set_visible(true);
            status_lbl.set_visible(false);
            level_bar.set_draw(move |snapshot, w, h| {
                draw_level_bar(snapshot, w, h, ratio, is_muted);
            });
            if is_muted {
                right_lbl.set_text("Tắt tiếng");
                right_lbl.add_css_class("dim");
            } else {
                let pct = (level.clamp(0.0, 1.5) * 100.0).round() as u16;
                right_lbl.set_text(&format!("{pct}%"));
                right_lbl.remove_css_class("dim");
            }
            right_lbl.set_visible(true);
        }
        OsdDisplay::PowerAc { percentage } => {
            show_status_text(level_bar, status_lbl, right_lbl, "Đã cắm sạc", *percentage);
        }
        OsdDisplay::PowerBattery { percentage } => {
            show_status_text(level_bar, status_lbl, right_lbl, "Dùng pin", *percentage);
        }
        OsdDisplay::LowBattery { percentage } => {
            show_status_text(
                level_bar,
                status_lbl,
                right_lbl,
                "Pin yếu",
                Some(*percentage),
            );
        }
        OsdDisplay::Bluetooth {
            name,
            connected,
            battery,
        } => {
            let text = if *connected {
                format!("{name} · Đã kết nối")
            } else {
                format!("{name} · Đã ngắt")
            };
            show_status_text(level_bar, status_lbl, right_lbl, &text, *battery);
        }
    }
}

fn show_status_text(
    level_bar: &GskCanvas,
    status_lbl: &gtk::Label,
    right_lbl: &gtk::Label,
    text: &str,
    pct: Option<u8>,
) {
    level_bar.set_visible(false);
    status_lbl.set_text(text);
    status_lbl.set_visible(true);
    right_lbl.remove_css_class("dim");
    match pct {
        Some(p) => {
            right_lbl.set_text(&format!("{p}%"));
            right_lbl.set_visible(true);
        }
        None => {
            right_lbl.set_text("");
            right_lbl.set_visible(false);
        }
    }
}

fn resolve_icon_name(display: &OsdDisplay) -> &str {
    match display {
        OsdDisplay::Level {
            kind,
            level,
            muted,
            icon,
            ..
        } => {
            if let Some(custom) = icon.as_deref().filter(|s| !s.is_empty()) {
                return custom;
            }
            match kind {
                OsdKind::Volume => {
                    if *muted || *level <= 0.0 {
                        "audio-volume-muted-symbolic"
                    } else if *level < 0.34 {
                        "audio-volume-low-symbolic"
                    } else if *level < 0.67 {
                        "audio-volume-medium-symbolic"
                    } else {
                        "audio-volume-high-symbolic"
                    }
                }
                OsdKind::Mic => {
                    if *muted {
                        "microphone-sensitivity-muted-symbolic"
                    } else {
                        "microphone-sensitivity-high-symbolic"
                    }
                }
                OsdKind::Brightness => "display-brightness-symbolic",
            }
        }
        OsdDisplay::PowerAc { .. } => "ac-adapter-symbolic",
        OsdDisplay::PowerBattery { percentage } => {
            if percentage.is_some_and(|p| p <= 20) {
                "battery-low-symbolic"
            } else {
                "battery-good-symbolic"
            }
        }
        OsdDisplay::LowBattery { .. } => "battery-low-symbolic",
        OsdDisplay::Bluetooth { connected, .. } => {
            if *connected {
                "bluetooth-active-symbolic"
            } else {
                "bluetooth-disabled-symbolic"
            }
        }
    }
}

fn draw_level_bar(snapshot: &gtk::Snapshot, w: f64, h: f64, ratio: f64, muted: bool) {
    let r = h / 2.0;
    let track = rounded_rect(0.0, 0.0, w, h, r);
    snapshot.push_rounded_clip(&track);
    snapshot.append_color(&rgba(1.0, 1.0, 1.0, 0.20), &grect(0.0, 0.0, w, h));
    snapshot.pop();

    let clamped = ratio.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let fill_w = (w * clamped).clamp(h.min(w), w);
        let fill = rounded_rect(0.0, 0.0, fill_w, h, r);
        let alpha = if muted { 0.35 } else { 0.78 };
        snapshot.push_rounded_clip(&fill);
        snapshot.append_color(&rgba(1.0, 1.0, 1.0, alpha), &grect(0.0, 0.0, fill_w, h));
        snapshot.pop();
    }
}
