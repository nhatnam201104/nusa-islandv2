//! Tin `calendar.*` (Mốc 6a). Định dạng đầy đủ được triển khai ở Pha 1B.

use serde::Serialize;

use super::PREFIX;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum CalendarIn {}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum CalendarOut {}

/// Parse tin `calendar.<name>`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<CalendarIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
