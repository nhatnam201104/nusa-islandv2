//! Tin `clipboard.*` từ extension. Mốc 4 thêm tin vào [`ClipboardIn`] và nhánh tương ứng trong [`parse`],
//! mục "clipboard" của `docs/protocol.md` ghi hình dạng trên dây.

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardIn {}

/// Parse tin `clipboard.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<ClipboardIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
