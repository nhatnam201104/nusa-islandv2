//! Feature `clipboard` (lịch sử clipboard, Mốc 4). Chỗ dành sẵn từ nền chung: đăng ký nhưng chưa làm gì.

pub mod protocol;

use super::{Feature, FeatureId};

/// Tiền tố tên tin của feature: `clipboard.<tên>` (nền chung Q1).
pub const PREFIX: &str = "clipboard";

#[derive(Default)]
pub struct Clipboard;

impl Clipboard {
    pub fn new() -> Self {
        Self
    }
}

impl Feature for Clipboard {
    fn id(&self) -> FeatureId {
        FeatureId::Clipboard
    }
}
