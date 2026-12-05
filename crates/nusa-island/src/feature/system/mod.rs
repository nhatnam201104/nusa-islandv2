//! Feature `system` (hệ thống và OSD, Mốc 3). Chỗ dành sẵn từ nền chung: đăng ký nhưng chưa làm gì.

pub mod protocol;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `system.<tên>` (nền chung Q1).
pub const PREFIX: &str = "system";

pub struct System;

impl Feature for System {
    fn id(&self) -> FeatureId {
        FeatureId::System
    }
}
