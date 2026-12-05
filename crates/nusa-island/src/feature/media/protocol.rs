//! Tin `media.*` từ extension. Mốc 2 thêm tin vào [`MediaIn`] và nhánh tương ứng trong [`parse`],
//! mục "media" của `docs/protocol.md` ghi hình dạng trên dây.

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Chưa có tin nào: enum rỗng, không có giá trị nào thuộc kiểu này.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaIn {}

/// Parse tin `media.<name>`. `value` là cả object, kể cả trường `t`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<MediaIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
