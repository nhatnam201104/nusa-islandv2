//! Vị trí nội dung trong surface (nền chung T5): thuần, không GTK. Phần GTK ở `notch::content`.
//!
//! Gốc toạ độ của nội dung là góc trên trái **thân** panel (không tính tai), như mẫu của spike.

use crate::feature::{FeatureId, HomeSlot};
use crate::metrics::{COLLAPSED, MAX_COLLAPSED_WIDTH, SURFACE_WIDTH, View};
use crate::protocol::DockSize;
use crate::shape::{Outline, Rect};

/// Bốn vạch chia dọc trên màn home 1050 × 146 (đo từ video, `views/home.py`).
pub const HOME_DIVIDERS_X: [f64; 4] = [224.0, 483.0, 654.0, 825.0];
pub const HOME_DIVIDER_TOP: f64 = 35.0;
pub const HOME_DIVIDER_BOTTOM: f64 = 138.0;

/// Toạ độ và cỡ của từng ô trên màn home (tính từ góc trên trái thân home 1050 × 146), nằm gọn
/// giữa các vạch chia 1 px và không đè lên vạch chia.
pub const fn home_slot_rect(slot: HomeSlot) -> Rect {
    let h = View::Home.size().height;
    let (x, w) = match slot {
        HomeSlot::Media => (0.0, 224.0),
        HomeSlot::Timer => (225.0, 258.0),
        HomeSlot::Mixer => (484.0, 170.0),
        HomeSlot::Meters => (655.0, 170.0),
        HomeSlot::Week => (826.0, 224.0),
    };
    Rect { x, y: 0.0, w, h }
}

/// Ép bề rộng thu gọn tuỳ chọn về `[COLLAPSED.width, MAX_COLLAPSED_WIDTH]`.
/// Giá trị không hữu hạn (NaN/∞) coi như không đặt (dùng chuẩn).
pub fn clamp_collapsed_width(width: f64) -> Option<f64> {
    width
        .is_finite()
        .then(|| width.clamp(COLLAPSED.width, MAX_COLLAPSED_WIDTH))
}

/// Hình thu gọn (dính mép hoặc viên nang ghép thanh) cho một feature có hoặc không có bề rộng
/// riêng. Khi ghép thanh, bề rộng không nhỏ hơn viên nang `dock`.
pub fn collapsed_outline(dock: Option<DockSize>, custom_width: Option<f64>) -> Outline {
    let width = custom_width.and_then(clamp_collapsed_width);
    match (dock, width) {
        (None, None) => Outline::collapsed(),
        (None, Some(w)) => Outline::collapsed_wide(w),
        (Some(dock), None) => Outline::docked(dock),
        (Some(dock), Some(w)) => {
            let mut o = Outline::docked(dock);
            o.width = o.width.max(w);
            o
        }
    }
}

/// Một lớp nội dung của notch: một màn của panel mở rộng, hoặc dạng thu gọn của feature giữ activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    View(View),
    Collapsed(FeatureId),
}

/// Khung của lớp trong surface. Màn luôn ở giữa mép trên với cỡ của màn; dạng thu gọn theo thân
/// của hình đích (dính mép hoặc viên nang ghép thanh).
pub fn layer_rect(layer: Layer, target: &Outline) -> Rect {
    match layer {
        Layer::View(view) => {
            let size = view.size();
            Rect {
                x: (SURFACE_WIDTH - size.width) / 2.0,
                y: 0.0,
                w: size.width,
                h: size.height,
            }
        }
        Layer::Collapsed(_) => Rect {
            x: target.left(),
            y: 0.0,
            w: target.width,
            h: target.height,
        },
    }
}

/// Hai vùng của dạng thu gọn, tính từ góc trên trái thân: hình vuông cạnh bằng chiều cao, sát hai
/// mép. Thân hẹp hơn hai lần chiều cao thì mỗi vùng lấy một nửa, không chồng nhau.
pub fn collapsed_regions(width: f64, height: f64) -> (Rect, Rect) {
    let side = height.min(width / 2.0);
    (
        Rect {
            x: 0.0,
            y: 0.0,
            w: side,
            h: height,
        },
        Rect {
            x: width - side,
            y: 0.0,
            w: side,
            h: height,
        },
    )
}

/// Khung cắt nội dung khi đứng yên: chữ nhật bo góc theo thân, rẻ hơn cắt theo đường viền.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RestClip {
    pub rect: Rect,
    /// Bán kính hai góc trên (viên nang bo lồi; notch có tai thì 0).
    pub top: f64,
    pub bottom: f64,
}

pub fn rest_clip(outline: &Outline) -> RestClip {
    let o = outline.clamped();
    RestClip {
        rect: Rect {
            x: o.left(),
            y: 0.0,
            w: o.width,
            h: o.height,
        },
        top: (o.top_radius - o.ear).max(0.0),
        bottom: o.radius,
    }
}

/// Lớp nào vừa vào/ra khỏi cây vẽ: ra trước (`false`), vào sau (`true`), giữ thứ tự xuất hiện.
pub fn member_changes(before: &[Layer], after: &[Layer]) -> Vec<(Layer, bool)> {
    let gone = before
        .iter()
        .filter(|l| !after.contains(l))
        .map(|&l| (l, false));
    let came = after
        .iter()
        .filter(|l| !before.contains(l))
        .map(|&l| (l, true));
    gone.chain(came).collect()
}

#[cfg(test)]
mod tests;
