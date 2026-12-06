//! Tin giao thức `notifications.*`: nhận `notifications.config`, `notifications.sync`,
//! `notifications.incoming` từ extension và gửi `notifications.activate`, `notifications.dismiss`,
//! `notifications.clear`, `notifications.set_dnd` ra extension.

use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::{ProtocolError, semantic};

pub const DEFAULT_ENABLED: bool = true;
pub const DEFAULT_BANNER_PREVIEW: bool = true;
pub const MIN_MAX_ITEMS: usize = 10;
pub const MAX_MAX_ITEMS: usize = 200;
pub const DEFAULT_MAX_ITEMS: usize = 50;

pub const MAX_APP_NAME_BYTES: usize = 128;
pub const MAX_ICON_BYTES: usize = 256;
pub const MAX_TITLE_BYTES: usize = 256;
pub const MAX_BODY_BYTES: usize = 512;

/// Mức độ khẩn cấp của thông báo (khớp `MessageTray.Urgency` của GNOME Shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationUrgency {
    Low,
    #[default]
    Normal,
    High,
    Critical,
}

/// Một thông báo đã chuẩn hoá để giữ trong danh sách và hiển thị trên UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: u64,
    pub app_name: String,
    pub icon: Option<String>,
    pub title: String,
    pub body: String,
    pub timestamp_ms: i64,
    pub urgency: NotificationUrgency,
    pub resident: bool,
}

/// Tin từ extension cho feature `notifications`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationsIn {
    Config {
        enabled: bool,
        banner_preview: bool,
        dnd: bool,
        max_items: usize,
    },
    Sync {
        items: Vec<NotificationItem>,
    },
    Incoming {
        item: NotificationItem,
    },
}

/// Tin từ feature `notifications` gửi ra extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "t")]
pub enum NotificationsOut {
    #[serde(rename = "notifications.activate")]
    Activate { id: u64 },
    #[serde(rename = "notifications.dismiss")]
    Dismiss { id: u64 },
    #[serde(rename = "notifications.clear")]
    Clear,
    #[serde(rename = "notifications.set_dnd")]
    SetDnd { dnd: bool },
}

const fn default_enabled() -> bool {
    DEFAULT_ENABLED
}

const fn default_banner_preview() -> bool {
    DEFAULT_BANNER_PREVIEW
}

const fn default_max_items() -> usize {
    DEFAULT_MAX_ITEMS
}

#[derive(Deserialize)]
struct WireConfig {
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default = "default_banner_preview")]
    banner_preview: bool,
    #[serde(default)]
    dnd: bool,
    #[serde(default = "default_max_items")]
    max_items: usize,
}

#[derive(Deserialize)]
struct WireItem {
    id: u64,
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    timestamp_ms: i64,
    #[serde(default)]
    urgency: NotificationUrgency,
    #[serde(default)]
    resident: bool,
}

#[derive(Deserialize)]
struct WireSync {
    items: Vec<WireItem>,
}

/// Cắt chuỗi an toàn theo ranh giới ký tự UTF-8 không vượt quá `max_bytes`.
pub(super) fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = 0usize;
    for (idx, ch) in input.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    input[..end].to_owned()
}

fn validate_wire_item(wire: WireItem, context: &str) -> Result<NotificationItem, ProtocolError> {
    if wire.id == 0 {
        return Err(semantic(format!("{context} `id` must be > 0")));
    }
    if wire.timestamp_ms < 0 {
        return Err(semantic(format!(
            "{context} `timestamp_ms` ({}) must be >= 0",
            wire.timestamp_ms
        )));
    }
    let icon = wire
        .icon
        .map(|s| truncate_utf8(s.trim(), MAX_ICON_BYTES))
        .filter(|s| !s.is_empty());
    Ok(NotificationItem {
        id: wire.id,
        app_name: truncate_utf8(wire.app_name.trim(), MAX_APP_NAME_BYTES),
        icon,
        title: truncate_utf8(wire.title.trim(), MAX_TITLE_BYTES),
        body: truncate_utf8(wire.body.trim(), MAX_BODY_BYTES),
        timestamp_ms: wire.timestamp_ms,
        urgency: wire.urgency,
        resident: wire.resident,
    })
}

/// Parse tin `notifications.<name>`. `value` là cả object JSON, kể cả trường `"t"`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<NotificationsIn, ProtocolError> {
    match name {
        "config" => {
            let wire: WireConfig = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if !(MIN_MAX_ITEMS..=MAX_MAX_ITEMS).contains(&wire.max_items) {
                return Err(semantic(format!(
                    "notifications.config `max_items` ({}) must be in {MIN_MAX_ITEMS}..={MAX_MAX_ITEMS}",
                    wire.max_items
                )));
            }
            Ok(NotificationsIn::Config {
                enabled: wire.enabled,
                banner_preview: wire.banner_preview,
                dnd: wire.dnd,
                max_items: wire.max_items,
            })
        }
        "sync" => {
            let wire: WireSync = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if wire.items.len() > MAX_MAX_ITEMS {
                return Err(semantic(format!(
                    "notifications.sync accepts at most {MAX_MAX_ITEMS} items, got {}",
                    wire.items.len()
                )));
            }
            let items = wire
                .items
                .into_iter()
                .enumerate()
                .map(|(i, item)| validate_wire_item(item, &format!("notifications.sync[{i}]")))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(NotificationsIn::Sync { items })
        }
        "incoming" => {
            let wire: WireItem = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            let item = validate_wire_item(wire, "notifications.incoming")?;
            Ok(NotificationsIn::Incoming { item })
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
    fn parses_config_with_defaults_and_bounds() {
        let msg = parse_line(r#"{"t":"notifications.config"}"#).unwrap();
        assert_eq!(
            msg,
            Inbound::Feature(FeatureIn::Notifications(NotificationsIn::Config {
                enabled: true,
                banner_preview: true,
                dnd: false,
                max_items: DEFAULT_MAX_ITEMS,
            }))
        );

        let custom = parse_line(
            r#"{"t":"notifications.config","enabled":false,"banner_preview":false,"dnd":true,"max_items":200}"#,
        )
        .unwrap();
        assert_eq!(
            custom,
            Inbound::Feature(FeatureIn::Notifications(NotificationsIn::Config {
                enabled: false,
                banner_preview: false,
                dnd: true,
                max_items: 200,
            }))
        );

        for bad in [0, 9, 201] {
            let err = parse_line(&format!(
                r#"{{"t":"notifications.config","max_items":{bad}}}"#
            ))
            .unwrap_err();
            assert!(matches!(err, ProtocolError::Semantic(_)), "{err:?}");
        }
    }

    #[test]
    fn parses_incoming_and_sync_and_truncates_utf8_safely() {
        let long_title = "🔔 ".repeat(120);
        let line = serde_json::json!({
            "t": "notifications.incoming",
            "id": 7,
            "app_name": "  Chat App  ",
            "icon": "  ",
            "title": long_title,
            "body": "Nội dung mẫu",
            "timestamp_ms": 1796544000000_i64,
            "urgency": "critical",
            "resident": true,
        })
        .to_string();
        let Inbound::Feature(FeatureIn::Notifications(NotificationsIn::Incoming { item })) =
            parse_line(&line).unwrap()
        else {
            panic!("expected incoming notification");
        };
        assert_eq!(item.id, 7);
        assert_eq!(item.app_name, "Chat App");
        assert_eq!(item.icon, None);
        assert!(item.title.len() <= MAX_TITLE_BYTES);
        assert_eq!(item.urgency, NotificationUrgency::Critical);
        assert!(item.resident);

        let sync = parse_line(
            r#"{"t":"notifications.sync","items":[{"id":1,"app_name":"Mail","icon":"mail-unread-symbolic","title":"Hi","body":"There","timestamp_ms":10}]}"#,
        )
        .unwrap();
        assert!(matches!(
            sync,
            Inbound::Feature(FeatureIn::Notifications(NotificationsIn::Sync { items })) if items.len() == 1 && items[0].icon.as_deref() == Some("mail-unread-symbolic")
        ));
    }

    #[test]
    fn rejects_invalid_ids_timestamps_sync_overflow_and_unknown_message() {
        assert!(matches!(
            parse_line(r#"{"t":"notifications.incoming","id":0}"#).unwrap_err(),
            ProtocolError::Semantic(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"notifications.incoming","id":1,"timestamp_ms":-5}"#).unwrap_err(),
            ProtocolError::Semantic(_)
        ));

        let too_many: Vec<_> = (1..=201)
            .map(|id| serde_json::json!({ "id": id, "title": "x" }))
            .collect();
        let line = serde_json::json!({ "t": "notifications.sync", "items": too_many }).to_string();
        assert!(matches!(
            parse_line(&line).unwrap_err(),
            ProtocolError::Semantic(_)
        ));

        let unknown = parse_line(r#"{"t":"notifications.bogus"}"#).unwrap_err();
        assert_eq!(
            unknown,
            ProtocolError::unknown_message("notifications", "bogus")
        );
    }

    #[test]
    fn encodes_outbound_messages_as_single_line_json() {
        let encoded: Vec<serde_json::Value> = [
            NotificationsOut::Activate { id: 12 },
            NotificationsOut::Dismiss { id: 34 },
            NotificationsOut::Clear,
            NotificationsOut::SetDnd { dnd: true },
        ]
        .into_iter()
        .map(|msg| {
            let line = encode_feature_line(&FeatureOut::Notifications(msg));
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
            serde_json::from_str(line.trim_end()).unwrap()
        })
        .collect();

        assert_eq!(encoded[0], serde_json::json!({"t":"notifications.activate","id":12}));
        assert_eq!(encoded[1], serde_json::json!({"t":"notifications.dismiss","id":34}));
        assert_eq!(encoded[2], serde_json::json!({"t":"notifications.clear"}));
        assert_eq!(encoded[3], serde_json::json!({"t":"notifications.set_dnd","dnd":true}));
    }
}
