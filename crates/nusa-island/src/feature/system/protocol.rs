//! Tin `system.*`. Mốc 3 thêm tin vào [`SystemIn`] (kèm nhánh trong [`parse`]) và [`SystemOut`];
//! mục "system" của `docs/protocol.md` ghi hình dạng trên dây.

use serde::Serialize;

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Tin từ extension. Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum SystemIn {}

/// Tin ra extension. Mỗi variant tự mang `t`, ví dụ `#[serde(tag = "t", rename = "system.state")]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum SystemOut {}

/// Parse tin `system.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<SystemIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
