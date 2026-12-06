//! Hình dạng notch dưới dạng dữ liệu thuần, không phụ thuộc GTK (T3 đổi sang `gsk::PathBuilder`).
//!
//! Đường viền: thân bo hai góc dưới, hai tai lõm nối vào mép trên màn hình. Khi ghép vào top bar
//! (`dock`) thì là viên nang, không tai. Dải kính ở đáy: đen đặc tới `glass_top`, mờ dần xuống đáy để
//! lộ lớp blur của extension (quyết định 9).

use crate::metrics::{
    COLLAPSED, COLLAPSED_EAR, COLLAPSED_RADIUS, EXPANDED_EAR, EXPANDED_RADIUS, GLASS_BOTTOM_ALPHA,
    GLASS_HEIGHT, GLASS_MIN_TOP_RATIO, GLASS_RIM_ALPHA, MAX_COLLAPSED_WIDTH, PanelSize,
    SURFACE_WIDTH, View,
};
use crate::motion::Lerp;
use crate::protocol::{DockSize, GlassRect};

/// Trọng số conic cho cung 1/4 đường tròn (√2 / 2).
pub const QUARTER_CIRCLE_WEIGHT: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Dưới ngưỡng này coi như không có kính (tránh vẽ gradient vô hình).
const GLASS_EPSILON: f64 = 0.001;
/// Ngưỡng gửi dải kính cho extension: mờ quá thì không cần blur.
const GLASS_REPORT_MIN: f64 = 0.02;
/// Viền sáng bắt đầu ở 45% phần kính tính từ `glass_top`.
const RIM_START_RATIO: f64 = 0.45;
/// Chiều cao tối thiểu để vẽ (px).
const MIN_DRAWABLE_HEIGHT: f64 = 0.5;
/// Điểm dừng giữa của gradient: 55% quãng từ `glass_top` xuống đáy.
const GRADIENT_MID_RATIO: f64 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    MoveTo(Point),
    LineTo(Point),
    ConicTo {
        ctrl: Point,
        end: Point,
        weight: f64,
    },
    Close,
}

fn quarter(ctrl: Point, end: Point) -> Segment {
    Segment::ConicTo {
        ctrl,
        end,
        weight: QUARTER_CIRCLE_WEIGHT,
    }
}

/// Thân panel nằm giữa theo trục ngang tại `center_x`, đỉnh ở y = 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    pub center_x: f64,
    pub width: f64,
    pub height: f64,
    /// Tai lõm nối thân vào mép trên màn hình.
    pub ear: f64,
    /// Góc trên bo lồi (viên nang ghép vào top bar). Góc trên thực tế là `top_radius − ear`:
    /// âm thì vẽ tai lõm, dương thì bo lồi, nên chuyển giữa hai dạng liền mạch.
    pub top_radius: f64,
    /// Góc dưới.
    pub radius: f64,
    /// 0: đen đặc, 1: dải kính đầy đủ.
    pub glass: f64,
}

impl Outline {
    pub const fn collapsed() -> Self {
        Self {
            center_x: SURFACE_WIDTH / 2.0,
            width: COLLAPSED.width,
            height: COLLAPSED.height,
            ear: COLLAPSED_EAR,
            top_radius: 0.0,
            radius: COLLAPSED_RADIUS,
            glass: 0.0,
        }
    }

    /// Notch thu gọn dính mép với bề rộng tuỳ chọn (vd. OSD hệ thống rộng hơn 232 px).
    /// Bề rộng được kẹp về `[COLLAPSED.width, MAX_COLLAPSED_WIDTH]`; không hữu hạn thì về chuẩn.
    pub fn collapsed_wide(width: f64) -> Self {
        let width = if width.is_finite() {
            width.clamp(COLLAPSED.width, MAX_COLLAPSED_WIDTH)
        } else {
            COLLAPSED.width
        };
        Self {
            width,
            ..Self::collapsed()
        }
    }

    pub const fn expanded_size(size: PanelSize) -> Self {
        Self {
            center_x: SURFACE_WIDTH / 2.0,
            width: size.width,
            height: size.height,
            ear: EXPANDED_EAR,
            top_radius: 0.0,
            radius: EXPANDED_RADIUS,
            glass: 1.0,
        }
    }

    pub const fn expanded(view: View) -> Self {
        Self::expanded_size(view.size())
    }

    /// Ẩn hẳn khi nhàn rỗi (quyết định 10): thu lên mép trên rồi thôi vẽ.
    pub const fn hidden() -> Self {
        Self {
            center_x: SURFACE_WIDTH / 2.0,
            width: COLLAPSED.width,
            height: 0.0,
            ear: 0.0,
            top_radius: 0.0,
            radius: 0.0,
            glass: 0.0,
        }
    }

    /// Còn đủ cao để vẽ. Dưới ngưỡng này thì bỏ qua thay vì vẽ một vạch 1 px.
    pub fn is_drawable(&self) -> bool {
        self.height >= MIN_DRAWABLE_HEIGHT
    }

    /// Viên nang ghép giữa top bar khi `hidetopbar` hiện thanh.
    pub fn docked(size: DockSize) -> Self {
        let height = f64::from(size.h);
        Self {
            center_x: SURFACE_WIDTH / 2.0,
            width: f64::from(size.w),
            height,
            ear: 0.0,
            top_radius: height / 2.0,
            radius: height / 2.0,
            glass: 0.0,
        }
    }

    pub fn left(&self) -> f64 {
        self.center_x - self.width / 2.0
    }

    pub fn right(&self) -> f64 {
        self.center_x + self.width / 2.0
    }

    /// Toạ độ y nơi bắt đầu chuyển từ đen sang kính.
    pub fn glass_top(&self) -> f64 {
        (self.height * GLASS_MIN_TOP_RATIO).max(self.height - GLASS_HEIGHT)
    }

    /// Độ loe của tai thực tế (sau khi trừ phần bo lồi).
    fn ear_reach(&self) -> f64 {
        (self.ear - self.top_radius).max(0.0)
    }

    /// Khung bao gồm cả hai tai.
    pub fn bounds(&self) -> Rect {
        let ear = self.ear_reach();
        Rect {
            x: self.left() - ear,
            y: 0.0,
            w: self.width + 2.0 * ear,
            h: self.height,
        }
    }

    /// Ép về hình hợp lệ: kích thước ≥ 1, tai ≤ nửa chiều cao, góc bo không vượt thân.
    pub fn clamped(self) -> Self {
        let width = self.width.max(1.0);
        let height = self.height.max(1.0);
        let ear = self.ear.clamp(0.0, height / 2.0);
        let top_radius = self.top_radius.min(width / 2.0).min(height / 2.0).max(0.0);
        let radius = self
            .radius
            .min(width / 2.0)
            .min(height - ear.max(top_radius))
            .max(0.0);
        Self {
            width,
            height,
            ear,
            top_radius,
            radius,
            ..self
        }
    }
}

impl Lerp for Outline {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self {
            center_x: f64::lerp(a.center_x, b.center_x, t),
            width: f64::lerp(a.width, b.width, t),
            height: f64::lerp(a.height, b.height, t),
            ear: f64::lerp(a.ear, b.ear, t),
            top_radius: f64::lerp(a.top_radius, b.top_radius, t),
            radius: f64::lerp(a.radius, b.radius, t),
            glass: f64::lerp(a.glass, b.glass, t),
        }
    }
}

/// Đường viền khép kín, chạy theo chiều kim đồng hồ từ góc trên trái.
///
/// Góc trên dùng chung một công thức cho tai lõm và góc bo lồi: điểm trên mép trên lệch
/// `top − ear` so với cạnh thân, control ở đúng góc thân, điểm cuối trên cạnh thân sâu `max(ear, top)`.
pub fn outline_path(o: &Outline) -> Vec<Segment> {
    let o = o.clamped();
    let (left, right, h, r) = (o.left(), o.right(), o.height, o.radius);
    let ear = o.ear_reach();
    let top = (o.top_radius - o.ear).max(0.0);
    let inset = top - ear;
    let side_top = ear.max(top);
    vec![
        Segment::MoveTo(pt(left + inset, 0.0)),
        Segment::LineTo(pt(right - inset, 0.0)),
        quarter(pt(right, 0.0), pt(right, side_top)), // góc trên phải: tai lõm hoặc bo lồi
        Segment::LineTo(pt(right, h - r)),
        quarter(pt(right, h), pt(right - r, h)),
        Segment::LineTo(pt(left + r, h)),
        quarter(pt(left, h), pt(left, h - r)),
        Segment::LineTo(pt(left, side_top)),
        quarter(pt(left, 0.0), pt(left + inset, 0.0)), // góc trên trái
        Segment::Close,
    ]
}

/// Viền sáng mảnh dọc hai cạnh và đáy trong vùng kính, kèm độ đục. `None` khi không có kính.
pub fn rim(o: &Outline) -> Option<(Vec<Segment>, f64)> {
    if o.glass <= GLASS_EPSILON {
        return None;
    }
    let o = o.clamped();
    let (left, right, h, r) = (o.left() + 0.5, o.right() - 0.5, o.height - 0.5, o.radius);
    let top = (o.glass_top() + (o.height - o.glass_top()) * RIM_START_RATIO).max(o.height - r);
    let path = vec![
        Segment::MoveTo(pt(left, top)),
        Segment::LineTo(pt(left, o.height - r)),
        quarter(pt(left, h), pt(o.left() + r, h)),
        Segment::LineTo(pt(o.right() - r, h)),
        quarter(pt(right, h), pt(right, o.height - r)),
        Segment::LineTo(pt(right, top)),
    ];
    Some((path, GLASS_RIM_ALPHA * o.glass))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub offset: f64,
    pub color: Rgba,
}

/// Cách tô bên trong đường viền. Gradient chạy dọc từ y = 0 tới y = `height`.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Solid(Rgba),
    Gradient(Vec<ColorStop>),
}

pub fn fill(o: &Outline) -> Fill {
    if o.glass <= GLASS_EPSILON {
        return Fill::Solid(Rgba::BLACK);
    }
    let o = o.clamped();
    let start = o.glass_top() / o.height;
    let bottom_alpha = 1.0 - (1.0 - GLASS_BOTTOM_ALPHA) * o.glass;
    let stop = |offset: f64, r, g, b, a| ColorStop {
        offset,
        color: Rgba { r, g, b, a },
    };
    Fill::Gradient(vec![
        stop(0.0, 0.0, 0.0, 0.0, 1.0),
        stop(start, 0.0, 0.0, 0.0, 1.0),
        stop(
            (start + (1.0 - start) * GRADIENT_MID_RATIO).min(1.0),
            0.02,
            0.02,
            0.03,
            (1.0 + bottom_alpha) / 2.0,
        ),
        stop(1.0, 0.04, 0.04, 0.06, bottom_alpha),
    ])
}

fn half_px(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

/// Dải kính gửi extension (tin `glass`), làm tròn tới 0,5 px để không gửi lại khi chỉ lệch rất nhỏ.
pub fn glass_rect(o: &Outline) -> Option<GlassRect> {
    if o.glass <= GLASS_REPORT_MIN {
        return None;
    }
    let o = o.clamped();
    let x0 = half_px(o.left());
    let x1 = half_px(o.right());
    let y0 = half_px(o.glass_top());
    let y1 = half_px(o.height);
    Some(GlassRect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.0),
        h: (y1 - y0).max(0.0),
        r: half_px(o.radius),
    })
}

#[cfg(test)]
mod tests;
