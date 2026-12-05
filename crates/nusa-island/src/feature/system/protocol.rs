//! Tin `system.*` từ extension. Mốc 3 thêm tin vào [`SystemIn`] và nhánh tương ứng trong [`parse`],
//! mục "system" của `docs/protocol.md` ghi hình dạng trên dây.

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum SystemIn {}

/// Parse tin `system.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<SystemIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
