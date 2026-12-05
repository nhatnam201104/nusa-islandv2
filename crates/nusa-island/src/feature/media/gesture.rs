//! Tích luỹ thao tác cuộn để chuyển bài trên dạng thu gọn, ô Media và màn nhạc (Mốc 2, T10, Q5).
//!
//! Thuần, không phụ thuộc GTK hay thời gian hệ thống (nhận `now_ms` từ ngoài để unit test xác định).

/// Ngưỡng tích luỹ vuốt ngang trên touchpad trước khi đổi bài (Q5).
#[allow(dead_code)] // Dùng bởi module view/ (T10).
pub(super) const TOUCHPAD_THRESHOLD_PX: f64 = 40.0;
/// Thời gian khoá sau mỗi lần đổi bài thành công (Q5).
#[allow(dead_code)] // Dùng bởi module view/ (T10).
pub(super) const COOLDOWN_MS: u64 = 600;

/// Hành động chuyển bài sinh ra từ thao tác cuộn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Dùng bởi module view/ (T10).
pub(super) enum ScrollAction {
    Next,
    Prev,
}

/// Bộ tích luỹ cuộn theo trục ngang (touchpad) và nấc rời (bánh xe chuột), kèm khoá chống lặp.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[allow(dead_code)] // Dùng bởi module view/ (T10).
pub(super) struct ScrollAccumulator {
    dx_accum: f64,
    cooldown_until: u64,
}

#[allow(dead_code)] // Dùng bởi module view/ (T10).
impl ScrollAccumulator {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Xử lý một sự kiện cuộn; trả về [`ScrollAction`] khi đủ ngưỡng, không bị khoá và player hỗ trợ.
    pub(super) fn on_scroll(
        &mut self,
        dx: f64,
        dy: f64,
        is_discrete: bool,
        now_ms: u64,
        can_next: bool,
        can_prev: bool,
    ) -> Option<ScrollAction> {
        if now_ms < self.cooldown_until {
            self.dx_accum = 0.0;
            return None;
        }

        if is_discrete {
            self.dx_accum = 0.0;
            if !dy.is_finite() || dy == 0.0 {
                return None;
            }
            let action = if dy > 0.0 {
                can_next.then_some(ScrollAction::Next)
            } else {
                can_prev.then_some(ScrollAction::Prev)
            };
            if action.is_some() {
                self.cooldown_until = now_ms.saturating_add(COOLDOWN_MS);
            }
            return action;
        }

        if !dx.is_finite() {
            return None;
        }
        self.dx_accum += dx;

        if self.dx_accum >= TOUCHPAD_THRESHOLD_PX {
            self.dx_accum = 0.0;
            if can_next {
                self.cooldown_until = now_ms.saturating_add(COOLDOWN_MS);
                return Some(ScrollAction::Next);
            }
            return None;
        }

        if self.dx_accum <= -TOUCHPAD_THRESHOLD_PX {
            self.dx_accum = 0.0;
            if can_prev {
                self.cooldown_until = now_ms.saturating_add(COOLDOWN_MS);
                return Some(ScrollAction::Prev);
            }
            return None;
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discrete_wheel_emits_single_step_and_respects_cooldown() {
        let mut acc = ScrollAccumulator::new();
        assert_eq!(
            acc.on_scroll(0.0, 1.0, true, 1000, true, true),
            Some(ScrollAction::Next)
        );
        // Trong vòng 600 ms bị khoá.
        assert_eq!(acc.on_scroll(0.0, -1.0, true, 1599, true, true), None);
        // Đúng 600 ms thì nhận lại.
        assert_eq!(
            acc.on_scroll(0.0, -1.0, true, 1600, true, true),
            Some(ScrollAction::Prev)
        );
        // dy == 0 hoặc NaN không làm gì.
        assert_eq!(acc.on_scroll(0.0, 0.0, true, 2500, true, true), None);
        assert_eq!(acc.on_scroll(0.0, f64::NAN, true, 2500, true, true), None);
    }

    #[test]
    fn touchpad_accumulates_to_threshold_and_absorbs_swipe_burst() {
        let mut acc = ScrollAccumulator::new();
        // Dưới ngưỡng 40 px: chưa phát lệnh.
        assert_eq!(acc.on_scroll(15.0, 0.0, false, 100, true, true), None);
        assert_eq!(acc.on_scroll(20.0, 0.0, false, 110, true, true), None);
        // Đạt 45 px → phát 1 lệnh Next và khoá 600 ms.
        assert_eq!(
            acc.on_scroll(10.0, 0.0, false, 120, true, true),
            Some(ScrollAction::Next)
        );
        // Tổng 120 px liên tiếp trong burst vẫn chỉ là 1 lệnh.
        assert_eq!(acc.on_scroll(40.0, 0.0, false, 130, true, true), None);
        assert_eq!(acc.on_scroll(35.0, 0.0, false, 200, true, true), None);
        // Hết khoá, tích luỹ mới theo chiều ngược lại phải đủ -40 px (không bị dư từ burst cũ).
        assert_eq!(acc.on_scroll(-30.0, 0.0, false, 720, true, true), None);
        assert_eq!(
            acc.on_scroll(-10.0, 0.0, false, 730, true, true),
            Some(ScrollAction::Prev)
        );
    }

    #[test]
    fn gated_capabilities_suppress_action_without_cooldown() {
        let mut acc = ScrollAccumulator::new();
        assert_eq!(acc.on_scroll(0.0, 1.0, true, 100, false, true), None);
        // Không bị khoá vì lệnh trước bị chặn bởi `!can_next`.
        assert_eq!(
            acc.on_scroll(0.0, -1.0, true, 110, false, true),
            Some(ScrollAction::Prev)
        );

        let mut acc2 = ScrollAccumulator::new();
        assert_eq!(acc2.on_scroll(45.0, 0.0, false, 100, false, true), None);
        assert_eq!(
            acc2.on_scroll(-40.0, 0.0, false, 110, false, true),
            Some(ScrollAction::Prev)
        );
        assert_eq!(acc2.on_scroll(f64::INFINITY, 0.0, false, 900, true, true), None);
    }

    #[test]
    fn rapid_sub_threshold_negative_scrolls_and_cooldown_expiry_boundaries() {
        let mut acc = ScrollAccumulator::new();
        assert_eq!(acc.on_scroll(-15.0, 0.0, false, 1000, true, true), None);
        assert_eq!(acc.on_scroll(-15.0, 0.0, false, 1010, true, true), None);
        assert_eq!(acc.on_scroll(-9.0, 0.0, false, 1020, true, true), None);
        // Chạm -40.0 px → Prev và khoá 600 ms tới 1630.
        assert_eq!(
            acc.on_scroll(-1.0, 0.0, false, 1030, true, true),
            Some(ScrollAction::Prev)
        );
        // Cuộn trong lúc khoá không được dồn tích luỹ sang sau khi hết khoá.
        assert_eq!(acc.on_scroll(35.0, 0.0, false, 1500, true, true), None);
        assert_eq!(acc.on_scroll(30.0, 0.0, false, 1629, true, true), None);
        // Đúng 1630 ms, +15 px chưa đủ ngưỡng 40 px vì tích luỹ trong lúc khoá đã bị xoá.
        assert_eq!(acc.on_scroll(15.0, 0.0, false, 1630, true, true), None);
        assert_eq!(
            acc.on_scroll(25.0, 0.0, false, 1640, true, true),
            Some(ScrollAction::Next)
        );
    }
}
