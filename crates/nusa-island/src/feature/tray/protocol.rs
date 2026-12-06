//! Tin `tray.*` (Mốc 6b). Định dạng đầy đủ được triển khai ở Pha 1C.

use serde::Serialize;

use super::PREFIX;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum TrayIn {}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum TrayOut {}

/// Parse tin `tray.<name>`.
pub fn parse(name: &str, _value: &serde_json::Value) -> Result<TrayIn, ProtocolError> {
    Err(ProtocolError::unknown_message(PREFIX, name))
}
