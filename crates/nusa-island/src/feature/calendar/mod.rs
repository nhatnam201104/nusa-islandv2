//! Feature `calendar` (Mốc 6a: Lịch tháng, dải tuần, bộ đếm giờ Pomodoro/Focus).
//! Khung stub ở Pha 0; phần logic, D-Bus CalendarServer, SQLite và GTK4 triển khai ở Pha 1B.

pub mod protocol;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `calendar.<tên>`.
pub const PREFIX: &str = "calendar";

#[derive(Default)]
pub struct Calendar;

impl Calendar {
    pub fn new() -> Self {
        Self
    }
}

impl Feature for Calendar {
    fn id(&self) -> FeatureId {
        FeatureId::Calendar
    }
}
