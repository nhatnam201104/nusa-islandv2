//! Tin giao thức `tray.*` (Mốc 6b): nhận `tray.dnd_hover`, `tray.config`, `tray.add_uris`,
//! `tray.clear` từ extension và chỉ gửi `tray.status` (số lượng mục) ra extension.

use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::ProtocolError;

pub const DEFAULT_ENABLED: bool = true;
pub const MIN_MAX_ITEMS: usize = 10;
pub const MAX_MAX_ITEMS: usize = 200;
pub const DEFAULT_MAX_ITEMS: usize = 50;
pub const MAX_URIS_PER_MESSAGE: usize = 64;
pub const MAX_URI_BYTES: usize = 4096;

/// Tin từ extension cho feature `tray`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayIn {
    DndHover { active: bool },
    Config { enabled: bool, max_items: usize },
    AddUris { uris: Vec<String> },
    Clear,
}

/// Tin từ feature `tray` gửi ra extension.
/// Chỉ mang `count`, tuyệt đối không gửi đường dẫn hoặc tên tệp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "t")]
pub enum TrayOut {
    #[serde(rename = "tray.status")]
    Status { count: usize },
}

#[derive(Deserialize)]
struct WireDndHover {
    active: bool,
}

const fn default_enabled() -> bool {
    DEFAULT_ENABLED
}

const fn default_max_items() -> usize {
    DEFAULT_MAX_ITEMS
}

#[derive(Deserialize)]
struct WireConfig {
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default = "default_max_items")]
    max_items: usize,
}

#[derive(Deserialize)]
struct WireAddUris {
    uris: Vec<String>,
}

/// Kiểm tra một URI đơn lẻ có đạt chuẩn `file://` và `<= 4096` byte.
pub fn is_valid_file_uri(uri: &str) -> bool {
    uri.len() <= MAX_URI_BYTES && uri.starts_with("file://")
}

/// Parse tin `tray.<name>`. `value` là cả object JSON, kể cả trường `"t"`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<TrayIn, ProtocolError> {
    match name {
        "dnd_hover" => {
            let wire: WireDndHover = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            Ok(TrayIn::DndHover {
                active: wire.active,
            })
        }
        "config" => {
            let wire: WireConfig = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if !(MIN_MAX_ITEMS..=MAX_MAX_ITEMS).contains(&wire.max_items) {
                return Err(ProtocolError::Semantic(format!(
                    "tray.config `max_items` ({}) must be in {MIN_MAX_ITEMS}..={MAX_MAX_ITEMS}",
                    wire.max_items
                )));
            }
            Ok(TrayIn::Config {
                enabled: wire.enabled,
                max_items: wire.max_items,
            })
        }
        "add_uris" => {
            let wire: WireAddUris = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if wire.uris.len() > MAX_URIS_PER_MESSAGE {
                return Err(ProtocolError::Semantic(format!(
                    "tray.add_uris accepts at most {MAX_URIS_PER_MESSAGE} URIs, got {}",
                    wire.uris.len()
                )));
            }
            for (idx, uri) in wire.uris.iter().enumerate() {
                if uri.len() > MAX_URI_BYTES {
                    return Err(ProtocolError::Semantic(format!(
                        "tray.add_uris URI[{idx}] exceeds {MAX_URI_BYTES} bytes"
                    )));
                }
                if !uri.starts_with("file://") {
                    return Err(ProtocolError::Semantic(format!(
                        "tray.add_uris URI[{idx}] must start with `file://`"
                    )));
                }
            }
            Ok(TrayIn::AddUris { uris: wire.uris })
        }
        "clear" => {
            if !value.is_object() {
                return Err(ProtocolError::Invalid(
                    "tray.clear must be a JSON object".to_owned(),
                ));
            }
            Ok(TrayIn::Clear)
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::{FeatureIn, FeatureOut};
    use crate::protocol::{Inbound, encode_feature_line, parse_line};

    fn parse_tray(line: &str) -> Result<TrayIn, ProtocolError> {
        match parse_line(line)? {
            Inbound::Feature(FeatureIn::Tray(msg)) => Ok(msg),
            other => panic!("không phải tin tray: {other:?}"),
        }
    }

    #[test]
    fn parses_dnd_hover_and_clear() {
        assert_eq!(
            parse_tray(r#"{"t":"tray.dnd_hover","active":true}"#),
            Ok(TrayIn::DndHover { active: true })
        );
        assert_eq!(
            parse_tray(r#"{"t":"tray.dnd_hover","active":false}"#),
            Ok(TrayIn::DndHover { active: false })
        );
        assert_eq!(parse_tray(r#"{"t":"tray.clear"}"#), Ok(TrayIn::Clear));

        assert!(matches!(
            parse_tray(r#"{"t":"tray.dnd_hover"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_tray(r#"{"t":"tray.dnd_hover","active":"yes"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse("clear", &serde_json::json!("not-an-object")),
            Err(ProtocolError::Invalid(_))
        ));
    }

    #[test]
    fn parses_config_defaults_and_bounds() {
        assert_eq!(
            parse_tray(r#"{"t":"tray.config"}"#),
            Ok(TrayIn::Config {
                enabled: DEFAULT_ENABLED,
                max_items: DEFAULT_MAX_ITEMS,
            })
        );
        for max_items in [MIN_MAX_ITEMS, DEFAULT_MAX_ITEMS, MAX_MAX_ITEMS] {
            let line = format!(r#"{{"t":"tray.config","enabled":false,"max_items":{max_items}}}"#);
            assert_eq!(
                parse_tray(&line),
                Ok(TrayIn::Config {
                    enabled: false,
                    max_items,
                })
            );
        }

        for bad in [0, 9, 201, 500] {
            let line = format!(r#"{{"t":"tray.config","enabled":true,"max_items":{bad}}}"#);
            assert!(
                matches!(parse_tray(&line), Err(ProtocolError::Semantic(_))),
                "bad={bad}"
            );
        }

        assert!(matches!(
            parse_tray(r#"{"t":"tray.config","enabled":"true","max_items":50}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_tray(r#"{"t":"tray.config","enabled":true,"max_items":-1}"#),
            Err(ProtocolError::Invalid(_))
        ));
    }

    #[test]
    fn parses_add_uris_and_enforces_limits() {
        let valid_64: Vec<String> = (0..MAX_URIS_PER_MESSAGE)
            .map(|i| format!("file:///tmp/item-{i}.txt"))
            .collect();
        let line_64 = serde_json::json!({"t": "tray.add_uris", "uris": valid_64}).to_string();
        assert_eq!(
            parse_tray(&line_64),
            Ok(TrayIn::AddUris { uris: valid_64 })
        );

        // Đúng 4096 byte vẫn hợp lệ.
        let prefix = "file:///";
        let exact_uri = format!("{prefix}{}", "a".repeat(MAX_URI_BYTES - prefix.len()));
        assert_eq!(exact_uri.len(), MAX_URI_BYTES);
        let line_exact = serde_json::json!({"t": "tray.add_uris", "uris": [exact_uri]}).to_string();
        assert_eq!(
            parse_tray(&line_exact),
            Ok(TrayIn::AddUris {
                uris: vec![exact_uri]
            })
        );

        // Vượt 64 URI -> Semantic.
        let too_many: Vec<String> = (0..=MAX_URIS_PER_MESSAGE)
            .map(|i| format!("file:///tmp/item-{i}.txt"))
            .collect();
        let line_65 = serde_json::json!({"t": "tray.add_uris", "uris": too_many}).to_string();
        assert!(matches!(
            parse_tray(&line_65),
            Err(ProtocolError::Semantic(_))
        ));

        // Vượt 4096 byte -> Semantic.
        let over_uri = format!("{prefix}{}", "a".repeat(MAX_URI_BYTES - prefix.len() + 1));
        let line_over = serde_json::json!({"t": "tray.add_uris", "uris": [over_uri]}).to_string();
        assert!(matches!(
            parse_tray(&line_over),
            Err(ProtocolError::Semantic(_))
        ));

        // Không bắt đầu bằng file:// -> Semantic.
        for bad_uri in ["", "/tmp/file.txt", "https://example.com/a.txt", "FILE:///tmp/a"] {
            let line = serde_json::json!({"t": "tray.add_uris", "uris": [bad_uri]}).to_string();
            assert!(
                matches!(parse_tray(&line), Err(ProtocolError::Semantic(_))),
                "bad_uri={bad_uri}"
            );
        }

        assert!(matches!(
            parse_tray(r#"{"t":"tray.add_uris"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_tray(r#"{"t":"tray.add_uris","uris":"file:///tmp/a"}"#),
            Err(ProtocolError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_unknown_message_and_encodes_status_count_only() {
        let err = parse_tray(r#"{"t":"tray.unknown"}"#).unwrap_err();
        assert_eq!(err, ProtocolError::unknown_message("tray", "unknown"));

        let encoded = encode_feature_line(&FeatureOut::Tray(TrayOut::Status { count: 7 }));
        assert_eq!(encoded, "{\"t\":\"tray.status\",\"count\":7}\n");
        let parsed: serde_json::Value = serde_json::from_str(encoded.trim_end()).unwrap();
        assert_eq!(parsed, serde_json::json!({"t": "tray.status", "count": 7}));
    }

    #[test]
    fn docs_protocol_tray_examples_match_parser_and_encoder() {
        let doc = include_str!("../../../../../docs/protocol.md");
        let tray_section = doc
            .split("## tray (Mốc 6b)")
            .nth(1)
            .and_then(|rest| rest.split("\n---").next())
            .expect("docs/protocol.md phải có mục tray");

        let mut json_lines = Vec::new();
        let mut in_json_fence = false;
        for line in tray_section.lines() {
            let trimmed = line.trim();
            if trimmed == "```json" {
                in_json_fence = true;
                continue;
            }
            if trimmed == "```" {
                in_json_fence = false;
                continue;
            }
            if in_json_fence && !trimmed.is_empty() {
                json_lines.push(trimmed);
            }
        }
        assert!(json_lines.len() >= 5, "thiếu ví dụ tray.* trong docs/protocol.md");

        let mut saw_in = 0usize;
        let mut saw_out = false;
        for raw in json_lines {
            let val: serde_json::Value = serde_json::from_str(raw).expect("JSON mẫu hợp lệ");
            match val.get("t").and_then(serde_json::Value::as_str) {
                Some("tray.dnd_hover" | "tray.config" | "tray.add_uris" | "tray.clear") => {
                    assert!(parse_line(raw).is_ok(), "không parse được mẫu: {raw}");
                    saw_in += 1;
                }
                Some("tray.status") => {
                    let encoded: serde_json::Value = serde_json::from_str(
                        encode_feature_line(&FeatureOut::Tray(TrayOut::Status { count: 2 }))
                            .trim_end(),
                    )
                    .unwrap();
                    assert_eq!(val, encoded);
                    saw_out = true;
                }
                other => panic!("tin lạ trong mục tray của docs/protocol.md: {other:?}"),
            }
        }
        assert_eq!(saw_in, 4);
        assert!(saw_out);
    }
}
