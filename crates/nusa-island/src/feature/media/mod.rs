//! Feature `media` (nhạc qua MPRIS, Mốc 2). Chỗ dành sẵn từ nền chung: đăng ký nhưng chưa làm gì.

pub mod protocol;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `media.<tên>` (nền chung Q1).
pub const PREFIX: &str = "media";

#[derive(Default)]
pub struct Media;

impl Media {
    pub fn new() -> Self {
        Self
    }
}

impl Feature for Media {
    fn id(&self) -> FeatureId {
        FeatureId::Media
    }
}
