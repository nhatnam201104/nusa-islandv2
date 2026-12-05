//! Chuyển động theo thời gian, không phụ thuộc tốc độ khung hình.
//!
//! [`Tween`] chạy một giá trị (số, hoặc cả đường viền notch) tới đích theo đường ease-out đo từ video
//! (xem [`crate::metrics::MOTION_DURATION_S`]). [`Fade`] là nội suy tuyến tính 0 → 1 có trễ.
//! Cả hai bất biến: `advance` và `retarget` trả về bản mới.

use crate::metrics::{MOTION_DURATION_S, MOTION_EASE_POWER};

/// Giá trị nội suy được giữa hai đầu mút.
pub trait Lerp: Copy + PartialEq {
    fn lerp(a: Self, b: Self, t: f64) -> Self;
}

impl Lerp for f64 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        a + (b - a) * t
    }
}

/// `1 − (1 − t)^power`, với `t` ép về [0, 1]. NaN coi như 0.
pub fn ease_out(t: f64, power: f64) -> f64 {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    1.0 - (1.0 - t).powf(power)
}

/// Sai số cộng dồn khi cộng nhiều bước thời gian (vd. 58 × 1/144 s) không được làm lỡ mốc kết thúc.
const TIME_EPSILON_S: f64 = 1e-9;

/// Cộng `dt` vào `elapsed`, chốt về `duration` khi tới hoặc chỉ còn cách sai số làm tròn.
/// `dt` không dương hoặc NaN thì bỏ qua; +∞ thì kết thúc ngay.
fn advance_clock(elapsed: f64, dt: f64, duration: f64) -> f64 {
    if dt.is_nan() || dt <= 0.0 {
        return elapsed;
    }
    let next = elapsed + dt;
    if next >= duration - TIME_EPSILON_S {
        duration
    } else {
        next
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween<T: Lerp> {
    from: T,
    to: T,
    elapsed: f64,
    duration: f64,
    power: f64,
}

impl<T: Lerp> Tween<T> {
    /// Đứng yên tại `value`, dùng đường cong mặc định.
    pub fn settled(value: T) -> Self {
        Self {
            from: value,
            to: value,
            elapsed: MOTION_DURATION_S,
            duration: MOTION_DURATION_S,
            power: MOTION_EASE_POWER,
        }
    }

    /// Đổi đường cong. Tham số không hợp lệ (≤ 0 hoặc không hữu hạn) thì giữ nguyên.
    pub fn with_curve(self, duration: f64, power: f64) -> Self {
        let is_valid = |v: f64| v.is_finite() && v > 0.0;
        if !is_valid(duration) || !is_valid(power) {
            return self;
        }
        Self {
            duration,
            power,
            elapsed: self.elapsed.min(duration),
            ..self
        }
    }

    pub fn value(&self) -> T {
        T::lerp(
            self.from,
            self.to,
            ease_out(self.elapsed / self.duration, self.power),
        )
    }

    pub fn target(&self) -> T {
        self.to
    }

    pub fn is_resting(&self) -> bool {
        self.elapsed >= self.duration
    }

    /// Chạy tới đích mới từ vị trí hiện tại, đủ một chu kỳ. Cùng đích thì giữ nguyên tiến độ.
    pub fn retarget(self, to: T) -> Self {
        if to == self.to {
            return self;
        }
        Self {
            from: self.value(),
            to,
            elapsed: 0.0,
            ..self
        }
    }

    pub fn advance(self, dt: f64) -> Self {
        Self {
            elapsed: advance_clock(self.elapsed, dt, self.duration),
            ..self
        }
    }
}

/// Nội suy tuyến tính 0 → 1 trong `duration`, bắt đầu sau `delay` (giây).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fade {
    elapsed: f64,
    duration: f64,
}

/// Thời lượng tối thiểu, tránh chia cho 0.
const MIN_FADE_S: f64 = 1e-3;

impl Fade {
    pub fn new(duration: f64, delay: f64) -> Self {
        let duration = if duration.is_finite() {
            duration.max(MIN_FADE_S)
        } else {
            MIN_FADE_S
        };
        let delay = if delay.is_finite() {
            delay.max(0.0)
        } else {
            0.0
        };
        Self {
            elapsed: -delay,
            duration,
        }
    }

    /// Fade đã xong (giá trị 1).
    pub fn finished() -> Self {
        Self {
            elapsed: MIN_FADE_S,
            duration: MIN_FADE_S,
        }
    }

    pub fn value(&self) -> f64 {
        (self.elapsed / self.duration).clamp(0.0, 1.0)
    }

    pub fn is_done(&self) -> bool {
        self.elapsed >= self.duration
    }

    pub fn advance(self, dt: f64) -> Self {
        Self {
            elapsed: advance_clock(self.elapsed, dt, self.duration),
            ..self
        }
    }
}

#[cfg(test)]
mod tests;
