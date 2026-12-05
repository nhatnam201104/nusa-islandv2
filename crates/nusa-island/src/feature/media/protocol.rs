//! Tin `media.*`. Mốc 2 thêm tin vào [`MediaIn`] (kèm nhánh trong [`parse`]) và [`MediaOut`];
//! mục "media" của `docs/protocol.md` ghi hình dạng trên dây.

use serde::Serialize;

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Tin từ extension. Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaIn {}

/// Tin ra extension. Mỗi variant tự mang `t`, ví dụ `#[serde(tag = "t", rename = "media.state")]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum MediaOut {}

/// Parse tin `media.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<MediaIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
