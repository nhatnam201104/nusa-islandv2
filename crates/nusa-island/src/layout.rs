//! Vị trí nội dung trong surface (nền chung T5): thuần, không GTK. Phần GTK ở `notch::content`.
//!
//! Gốc toạ độ của nội dung là góc trên trái **thân** panel (không tính tai), theo tỷ lệ 1,25×
//! (Quyết định 8). Màn `Home` co giãn động theo danh sách ô đang hiển thị (`HomeLayout`).

use crate::feature::{FeatureId, HomeSlot};
use crate::metrics::{COLLAPSED, MAX_COLLAPSED_WIDTH, PanelSize, SURFACE_WIDTH, View, pt, pt_px};
use crate::protocol::DockSize;
use crate::shape::{Outline, Rect};

/// Chiều cao cố định của màn `Home` (146 pt → 183 px @ 1,25×) và bề rộng tối thiểu khi không
/// hoặc ít widget (khớp dạng thu gọn 290 px để panel luôn rộng tối thiểu bằng `COLLAPSED`).
pub const HOME_HEIGHT: f64 = pt_px(146.0);
pub const HOME_DIVIDER_WIDTH: f64 = 1.0;
pub const HOME_MIN_WIDTH: f64 = COLLAPSED.width;

/// Bốn vạch chia dọc chuẩn khi bật đủ cả 5 ô trên màn `Home` 1312 × 183 px.
pub const HOME_DIVIDERS_X: [f64; 4] = [280.0, 603.0, 817.0, 1031.0];
pub const HOME_DIVIDER_TOP: f64 = pt(35.0);
pub const HOME_DIVIDER_BOTTOM: f64 = pt(138.0);

/// Ngưỡng kéo ra ngoài màn `Home` để bỏ widget khỏi tab Chính.
const DRAG_OUT_ABOVE_PX: f64 = pt(35.0);
const DRAG_OUT_SIDE_PX: f64 = pt(60.0);

/// Bề rộng từng ô trên màn `Home` theo tỷ lệ 1,25× (số nguyên chẵn cho các tổ hợp 3 ô & 5 ô).
pub const fn home_slot_width(slot: HomeSlot) -> f64 {
    match slot {
        HomeSlot::Media => 280.0,
        HomeSlot::Timer => 322.0,
        HomeSlot::Mixer => 213.0,
        HomeSlot::Meters => 213.0,
        HomeSlot::Week => 280.0,
    }
}

/// Kích thước chuẩn (rộng × cao) cho từng ô trên màn `Home`.
pub const fn home_slot_size(slot: HomeSlot) -> PanelSize {
    PanelSize {
        width: home_slot_width(slot),
        height: HOME_HEIGHT,
    }
}

/// Toạ độ và cỡ của từng ô trong bố cục đầy đủ 5 ô `1312 × 183`, nằm gọn giữa các vạch chia 1 px.
pub const fn home_slot_rect(slot: HomeSlot) -> Rect {
    let (x, w) = match slot {
        HomeSlot::Media => (0.0, home_slot_width(HomeSlot::Media)),
        HomeSlot::Timer => (281.0, home_slot_width(HomeSlot::Timer)),
        HomeSlot::Mixer => (604.0, home_slot_width(HomeSlot::Mixer)),
        HomeSlot::Meters => (818.0, home_slot_width(HomeSlot::Meters)),
        HomeSlot::Week => (1032.0, home_slot_width(HomeSlot::Week)),
    };
    Rect {
        x,
        y: 0.0,
        w,
        h: HOME_HEIGHT,
    }
}

const fn slot_bit(slot: HomeSlot) -> u8 {
    1 << slot.index()
}

/// Bố cục thuần, bất biến và `Copy` cho màn `Home` co giãn động theo:
/// - `available_mask`: tập ô hiện có feature làm chủ (hoặc đang bật `demo.fill`);
/// - `configured`: thứ tự & danh sách ô người dùng giữ trên tab Chính (đồng bộ GSettings `home-slots`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeLayout {
    configured: [HomeSlot; HomeSlot::COUNT],
    configured_len: u8,
    available_mask: u8,
}

impl Default for HomeLayout {
    fn default() -> Self {
        Self::full()
    }
}

impl HomeLayout {
    const ALL_MASK: u8 = (1 << HomeSlot::COUNT) - 1;

    /// Bố cục đủ cả 5 ô khả dụng và được bật theo thứ tự chuẩn (`HomeSlot::ALL`).
    pub const fn full() -> Self {
        Self {
            configured: HomeSlot::ALL,
            configured_len: HomeSlot::COUNT as u8,
            available_mask: Self::ALL_MASK,
        }
    }

    fn normalize(items: &[HomeSlot], available_mask: u8) -> Self {
        let mut configured = [HomeSlot::Media; HomeSlot::COUNT];
        let mut len = 0usize;
        let mut seen = 0u8;
        for &slot in items {
            let bit = slot_bit(slot);
            if seen & bit == 0 && len < HomeSlot::COUNT {
                seen |= bit;
                configured[len] = slot;
                len += 1;
            }
        }
        Self {
            configured,
            configured_len: len as u8,
            available_mask,
        }
    }

    /// Cập nhật tập ô có chủ (hoặc bật `demo.fill`), giữ nguyên cấu hình `home-slots` của người dùng.
    pub fn with_available(self, slots: &[HomeSlot]) -> Self {
        let mut mask = 0u8;
        for &slot in slots {
            mask |= slot_bit(slot);
        }
        Self {
            available_mask: mask,
            ..self
        }
    }

    /// Cập nhật danh sách và thứ tự ô người dùng chọn (lọc trùng giữ thứ tự xuất hiện đầu tiên).
    pub fn with_configured(self, slots: &[HomeSlot]) -> Self {
        Self::normalize(slots, self.available_mask)
    }

    pub fn is_available(&self, slot: HomeSlot) -> bool {
        (self.available_mask & slot_bit(slot)) != 0
    }

    /// Danh sách đầy đủ cần lưu xuống GSettings `home-slots`.
    pub fn configured_slots(&self) -> Vec<HomeSlot> {
        self.configured[..usize::from(self.configured_len)].to_vec()
    }

    /// Các ô thật sự đang hiện trên màn `Home` theo thứ tự trái → phải.
    pub fn active_slots(&self) -> Vec<HomeSlot> {
        self.configured[..usize::from(self.configured_len)]
            .iter()
            .copied()
            .filter(|&s| self.is_available(s))
            .collect()
    }

    /// Các ô có chủ (hoặc demo) nhưng đang bị người dùng ẩn khỏi tab Chính (dùng để khôi phục).
    pub fn hidden_available_slots(&self) -> Vec<HomeSlot> {
        let configured = self.configured_slots();
        HomeSlot::ALL
            .into_iter()
            .filter(|s| self.is_available(*s) && !configured.contains(s))
            .collect()
    }

    fn raw_slots_width(&self, active: &[HomeSlot]) -> f64 {
        if active.is_empty() {
            return 0.0;
        }
        let slots_w: f64 = active.iter().map(|&s| home_slot_width(s)).sum();
        slots_w + (active.len().saturating_sub(1) as f64) * HOME_DIVIDER_WIDTH
    }

    /// Kích thước màn `Home` tương ứng với các ô đang hiện (`>= HOME_MIN_WIDTH`).
    pub fn panel_size(&self) -> PanelSize {
        let active = self.active_slots();
        let width = self.raw_slots_width(&active).max(HOME_MIN_WIDTH);
        PanelSize {
            width,
            height: HOME_HEIGHT,
        }
    }

    /// Khung hình chữ nhật của từng ô đang hiện (toạ độ tương đối trong `HomeView`).
    /// Khi tổng bề rộng các ô nhỏ hơn `HOME_MIN_WIDTH` (vd. chỉ còn 1 ô `Mixer`), cụm ô được căn giữa.
    pub fn slot_rects(&self) -> Vec<(HomeSlot, Rect)> {
        let active = self.active_slots();
        if active.is_empty() {
            return Vec::new();
        }
        let raw_w = self.raw_slots_width(&active);
        let panel_w = raw_w.max(HOME_MIN_WIDTH);
        let mut x = if raw_w < panel_w {
            ((panel_w - raw_w) / 2.0).round()
        } else {
            0.0
        };
        active
            .into_iter()
            .map(|slot| {
                let w = home_slot_width(slot);
                let rect = Rect {
                    x,
                    y: 0.0,
                    w,
                    h: HOME_HEIGHT,
                };
                x += w + HOME_DIVIDER_WIDTH;
                (slot, rect)
            })
            .collect()
    }

    /// Toạ độ x của các vạch chia dọc `1 px` giữa những ô đang hiện.
    pub fn dividers_x(&self) -> Vec<f64> {
        let rects = self.slot_rects();
        if rects.len() <= 1 {
            return Vec::new();
        }
        rects[..rects.len() - 1]
            .iter()
            .map(|(_, r)| r.x + r.w)
            .collect()
    }

    /// Gỡ một ô khỏi cấu hình tab Chính.
    pub fn remove_slot(self, slot: HomeSlot) -> Self {
        let filtered: Vec<HomeSlot> = self
            .configured_slots()
            .into_iter()
            .filter(|&s| s != slot)
            .collect();
        Self::normalize(&filtered, self.available_mask)
    }

    /// Khôi phục một ô đã ẩn về cuối cấu hình tab Chính.
    pub fn restore_slot(self, slot: HomeSlot) -> Self {
        let mut configured = self.configured_slots();
        if !configured.contains(&slot) {
            configured.push(slot);
        }
        Self::normalize(&configured, self.available_mask)
    }

    /// Di chuyển `slot` (đang active) tới vị trí `target_active_index` trong danh sách ô đang hiện,
    /// giữ nguyên vị trí của các ô chưa có chủ (như `Timer`, `Week`) trong `configured`.
    pub fn move_slot(self, slot: HomeSlot, target_active_index: usize) -> Self {
        let mut active = self.active_slots();
        let Some(old_idx) = active.iter().position(|&s| s == slot) else {
            return self;
        };
        let target_idx = target_active_index.min(active.len().saturating_sub(1));
        if old_idx == target_idx {
            return self;
        }
        let item = active.remove(old_idx);
        active.insert(target_idx, item);

        let mut active_iter = active.into_iter();
        let mut configured = self.configured_slots();
        for s in &mut configured {
            if self.is_available(*s) {
                *s = active_iter.next().expect("active slot count matches");
            }
        }
        Self::normalize(&configured, self.available_mask)
    }

    /// Vị trí đích `0..active.len()` ứng với toạ độ ngang `x_in_home` khi kéo một ô để sắp xếp lại.
    pub fn drop_target_index(&self, x_in_home: f64) -> usize {
        let rects = self.slot_rects();
        if rects.is_empty() || !x_in_home.is_finite() {
            return 0;
        }
        for (idx, (_, r)) in rects.iter().enumerate() {
            if x_in_home < r.x + r.w + HOME_DIVIDER_WIDTH {
                return idx;
            }
        }
        rects.len() - 1
    }

    /// Toạ độ x để vẽ vạch chỉ báo vị trí chèn khi kéo `dragged` tới `target_active_index`.
    /// Trả `None` nếu đứng nguyên tại ô cũ.
    pub fn drop_indicator_x(&self, dragged: HomeSlot, target_active_index: usize) -> Option<f64> {
        let rects = self.slot_rects();
        let old_idx = rects.iter().position(|(s, _)| *s == dragged)?;
        if target_active_index >= rects.len() || target_active_index == old_idx {
            return None;
        }
        if target_active_index < old_idx {
            let r = rects[target_active_index].1;
            Some(if target_active_index == 0 {
                r.x
            } else {
                r.x - HOME_DIVIDER_WIDTH
            })
        } else {
            let r = rects[target_active_index].1;
            Some(if target_active_index + 1 == rects.len() {
                (r.x + r.w - 2.0).max(0.0)
            } else {
                r.x + r.w
            })
        }
    }

    /// Kéo ra ngoài phạm vi màn `Home` (xuống dưới đáy hoặc kéo xa mép trên/trái/phải) thì bỏ widget.
    pub fn is_drag_out_remove(&self, x_in_home: f64, y_in_home: f64) -> bool {
        if !x_in_home.is_finite() || !y_in_home.is_finite() {
            return false;
        }
        let panel_w = self.panel_size().width;
        y_in_home > HOME_HEIGHT
            || y_in_home < -DRAG_OUT_ABOVE_PX
            || x_in_home < -DRAG_OUT_SIDE_PX
            || x_in_home > panel_w + DRAG_OUT_SIDE_PX
    }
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

/// Khung đặt một màn mở rộng ở giữa mép trên surface theo kích thước thực của nó.
pub fn view_layer_rect(size: PanelSize) -> Rect {
    Rect {
        x: (SURFACE_WIDTH - size.width) / 2.0,
        y: 0.0,
        w: size.width,
        h: size.height,
    }
}

/// Khung của lớp trong surface. Màn luôn ở giữa mép trên với cỡ của màn; dạng thu gọn theo thân
/// của hình đích (dính mép hoặc viên nang ghép thanh).
pub fn layer_rect(layer: Layer, target: &Outline) -> Rect {
    match layer {
        Layer::View(view) => view_layer_rect(view.size()),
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
