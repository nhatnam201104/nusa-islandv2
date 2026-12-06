//! Feature `tray` (Mốc 6b: Khay giữ tệp kéo-thả tạm).
//! Khung stub ở Pha 0; phần SQLite, kéo-thả GTK4 và tự mở khi kéo DND triển khai ở Pha 1C.

pub mod protocol;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `tray.<tên>`.
pub const PREFIX: &str = "tray";

#[derive(Default)]
pub struct Tray;

impl Tray {
    pub fn new() -> Self {
        Self
    }
}

impl Feature for Tray {
    fn id(&self) -> FeatureId {
        FeatureId::Tray
    }
}
