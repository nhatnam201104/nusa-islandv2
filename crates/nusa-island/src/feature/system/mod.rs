//! Feature `system` (hệ thống và OSD, Mốc 3). Chỗ dành sẵn từ nền chung: đăng ký nhưng chưa làm gì.

pub mod meters;
pub mod protocol;
pub mod state;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `system.<tên>` (nền chung Q1).
pub const PREFIX: &str = "system";

#[derive(Default)]
pub struct System;

impl System {
    pub fn new() -> Self {
        Self
    }
}

impl Feature for System {
    fn id(&self) -> FeatureId {
        FeatureId::System
    }
}
