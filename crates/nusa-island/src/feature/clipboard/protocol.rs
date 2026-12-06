//! Tin `clipboard.*` (Mốc 4): nhận `clipboard.copied` / `clipboard.config` từ extension
//! và gửi `clipboard.write` ra extension. Định dạng trên dây: mục `## clipboard` trong `docs/protocol.md`.

use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Độ dài tối đa của nội dung `clipboard.copied` (32 KiB UTF-8, đảm bảo dưới `MAX_LINE_BYTES = 64 KiB`).
pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 32 * 1024;
pub const MIN_MAX_ITEMS: usize = 10;
pub const MAX_MAX_ITEMS: usize = 1000;
pub const DEFAULT_MAX_ITEMS: usize = 200;

/// Tin từ extension cho feature `clipboard`.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardIn {
    Copied { text: String },
    Config { max_items: usize },
}

/// Tin từ feature `clipboard` gửi ra extension.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum ClipboardOut {
    #[serde(rename = "clipboard.write")]
    Write { text: String },
}

#[derive(Deserialize)]
struct WireCopied {
    text: String,
}

#[derive(Deserialize)]
struct WireConfig {
    max_items: usize,
}

/// Parse tin `clipboard.<name>`. `value` là cả object JSON, kể cả trường `t`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<ClipboardIn, ProtocolError> {
    match name {
        "copied" => {
            let wire: WireCopied = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if wire.text.is_empty() {
                return Err(ProtocolError::Invalid(
                    "clipboard.copied `text` must not be empty".to_owned(),
                ));
            }
            if wire.text.len() > MAX_CLIPBOARD_TEXT_BYTES {
                return Err(ProtocolError::Invalid(format!(
                    "clipboard.copied `text` exceeds {MAX_CLIPBOARD_TEXT_BYTES} bytes"
                )));
            }
            Ok(ClipboardIn::Copied { text: wire.text })
        }
        "config" => {
            let wire: WireConfig = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if !(MIN_MAX_ITEMS..=MAX_MAX_ITEMS).contains(&wire.max_items) {
                return Err(ProtocolError::Semantic(format!(
                    "clipboard.config `max_items` ({}) must be in {MIN_MAX_ITEMS}..={MAX_MAX_ITEMS}",
                    wire.max_items
                )));
            }
            Ok(ClipboardIn::Config {
                max_items: wire.max_items,
            })
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::{FeatureIn, FeatureOut};
    use crate::protocol::{Inbound, encode_feature_line, parse_line};

    #[test]
    fn parses_copied_and_respects_32kib_boundary() {
        let parsed = parse_line(r#"{"t":"clipboard.copied","text":"xin chào 🌍"}"#).unwrap();
        assert_eq!(
            parsed,
            Inbound::Feature(FeatureIn::Clipboard(ClipboardIn::Copied {
                text: "xin chào 🌍".to_owned(),
            }))
        );

        let exact = "a".repeat(MAX_CLIPBOARD_TEXT_BYTES);
        let line = serde_json::json!({ "t": "clipboard.copied", "text": exact }).to_string();
        assert_eq!(
            parse_line(&line).unwrap(),
            Inbound::Feature(FeatureIn::Clipboard(ClipboardIn::Copied { text: exact }))
        );
    }

    #[test]
    fn rejects_empty_oversized_or_invalid_copied() {
        let err_empty = parse_line(r#"{"t":"clipboard.copied","text":""}"#).unwrap_err();
        assert!(matches!(err_empty, ProtocolError::Invalid(_)), "{err_empty:?}");

        let over = "a".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1);
        let line = serde_json::json!({ "t": "clipboard.copied", "text": over }).to_string();
        let err_over = parse_line(&line).unwrap_err();
        assert!(matches!(err_over, ProtocolError::Invalid(_)), "{err_over:?}");

        let err_missing = parse_line(r#"{"t":"clipboard.copied"}"#).unwrap_err();
        assert!(matches!(err_missing, ProtocolError::Invalid(_)));

        let err_type = parse_line(r#"{"t":"clipboard.copied","text":123}"#).unwrap_err();
        assert!(matches!(err_type, ProtocolError::Invalid(_)));
    }

    #[test]
    fn parses_config_bounds_and_rejects_out_of_range() {
        for n in [MIN_MAX_ITEMS, DEFAULT_MAX_ITEMS, MAX_MAX_ITEMS] {
            let line = format!(r#"{{"t":"clipboard.config","max_items":{n}}}"#);
            assert_eq!(
                parse_line(&line).unwrap(),
                Inbound::Feature(FeatureIn::Clipboard(ClipboardIn::Config { max_items: n }))
            );
        }

        for bad in [0, 9, 1001, 5000] {
            let line = format!(r#"{{"t":"clipboard.config","max_items":{bad}}}"#);
            let err = parse_line(&line).unwrap_err();
            assert!(matches!(err, ProtocolError::Semantic(_)), "{bad}: {err:?}");
        }

        assert!(matches!(
            parse_line(r#"{"t":"clipboard.config"}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"clipboard.config","max_items":"200"}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"clipboard.config","max_items":-5}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
    }

    #[test]
    fn rejects_unknown_message_and_encodes_write() {
        let err = parse_line(r#"{"t":"clipboard.unknown"}"#).unwrap_err();
        assert_eq!(err, ProtocolError::unknown_message("clipboard", "unknown"));

        let encoded = encode_feature_line(&FeatureOut::Clipboard(ClipboardOut::Write {
            text: "xin chào".to_owned(),
        }));
        assert_eq!(encoded, "{\"t\":\"clipboard.write\",\"text\":\"xin chào\"}\n");
    }
}
