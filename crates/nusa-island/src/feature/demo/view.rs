//! Widget giả của `demo`: khối màu ở bốn góc và giữa màn để kiểm vị trí, cắt theo hình và cross-fade.

use gtk::prelude::*;

use super::{CollapsedParts, HomeSlot};
use crate::layout;
use crate::metrics::{View, pt};

/// Cạnh khối đánh dấu góc (tỷ lệ 1,25×).
const MARK: f64 = pt(16.0);
const CENTER_W: f64 = pt(80.0);
const CENTER_H: f64 = pt(40.0);

type Rgb = (f64, f64, f64);
const BLUE: Rgb = (0.25, 0.55, 1.0);
const MAGENTA: Rgb = (0.9, 0.3, 0.8);
const ORANGE: Rgb = (1.0, 0.62, 0.11);
const GREEN: Rgb = (0.24, 0.86, 0.52);
const CYAN: Rgb = (0.15, 0.82, 0.88);
const YELLOW: Rgb = (1.0, 0.86, 0.15);

fn block(w: f64, h: f64, color: Rgb, is_round: bool) -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.set_content_width(w as i32);
    area.set_content_height(h as i32);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.set_source_rgb(color.0, color.1, color.2);
        if is_round {
            cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0, 0.0, std::f64::consts::TAU);
        } else {
            cr.rectangle(0.0, 0.0, w, h);
        }
        // Lỗi cairo ở widget giả chỉ làm khối không hiện, không có gì để xử lý thêm.
        let _ = cr.fill();
    });
    area.upcast()
}

/// Màn giả cỡ `view.size()`: bốn khối ở bốn góc, một khối giữa nằm trên vùng kính.
pub fn panel(view: View) -> gtk::Widget {
    let size = view.size();
    let color = if view == View::Tray { MAGENTA } else { BLUE };
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    let corners = [
        (0.0, 0.0),
        (size.width - MARK, 0.0),
        (0.0, size.height - MARK),
        (size.width - MARK, size.height - MARK),
    ];
    for (x, y) in corners {
        fixed.put(&block(MARK, MARK, color, false), x, y);
    }
    fixed.put(
        &block(CENTER_W, CENTER_H, color, false),
        (size.width - CENTER_W) / 2.0,
        pt(50.0),
    );
    fixed.upcast()
}

/// Thu gọn cho activity dài (`Demo`): chấm cam bên trái, khối xanh lá bên phải.
pub fn collapsed() -> CollapsedParts {
    CollapsedParts {
        left: block(21.0, 21.0, ORANGE, true),
        right: block(10.0, 10.0, GREEN, false),
    }
}

/// Thu gọn cho activity ngắn (`DemoShort`): khối xanh dương bên trái, chấm vàng bên phải.
pub fn collapsed_short() -> CollapsedParts {
    CollapsedParts {
        left: block(18.0, 18.0, BLUE, false),
        right: block(12.0, 12.0, YELLOW, true),
    }
}

/// Khối màu lấp đầy đúng một ô của màn home (kiểm toạ độ 5 ô ở T7/T9).
pub fn slot_block(slot: HomeSlot) -> gtk::Widget {
    let size = layout::home_slot_size(slot);
    let color = match slot {
        HomeSlot::Media => ORANGE,
        HomeSlot::Timer => GREEN,
        HomeSlot::Mixer => BLUE,
        HomeSlot::Meters => MAGENTA,
        HomeSlot::Week => CYAN,
    };
    block(size.width, size.height, color, false)
}
