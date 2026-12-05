//! Tin `clipboard.*`. Mốc 4 thêm tin vào [`ClipboardIn`] (kèm nhánh trong [`parse`]) và [`ClipboardOut`];
//! mục "clipboard" của `docs/protocol.md` ghi hình dạng trên dây.

use serde::Serialize;

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Tin từ extension. Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardIn {}

/// Tin ra extension. Mỗi variant tự mang `t`, ví dụ `#[serde(tag = "t", rename = "clipboard.state")]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum ClipboardOut {}

/// Parse tin `clipboard.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<ClipboardIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
