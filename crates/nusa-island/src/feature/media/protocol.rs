//! Tin giao thức `media.*` (Mốc 2, Ghi chú T1): điều khiển từ extension (`MediaIn`)
//! và trạng thái player chính gửi ra extension (`MediaOut`).

use serde::{Deserialize, Serialize};

use super::PREFIX;
use super::mpris::{CanControls, PlaybackStatus};
use crate::protocol::ProtocolError;

/// Lệnh điều khiển player chính nhận từ extension (`media.control`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    Play,
    Pause,
    PlayPause,
    Next,
    Prev,
    Seek { ms: u64 },
    Shuffle { on: bool },
}

/// Tin từ extension gửi cho feature `media`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaIn {
    Control(ControlAction),
}

/// Thông tin chi tiết của player chính trên dây trong `media.state`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MediaStateWire {
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<String>,
    pub length_ms: Option<u64>,
    pub position_ms: u64,
    pub at_ms: u64,
    pub rate: f64,
    pub can: CanControls,
    pub shuffle: bool,
}

/// Tin gửi ra extension từ feature `media`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum MediaOut {
    #[serde(rename = "media.state")]
    State {
        player: Option<String>,
        #[serde(flatten)]
        info: Option<MediaStateWire>,
    },
}

impl MediaOut {
    /// Tạo bản tin khi không có player nào khả dụng (`{"t":"media.state","player":null}`).
    pub fn empty() -> Self {
        Self::State {
            player: None,
            info: None,
        }
    }
}

#[derive(Deserialize)]
struct WireControl {
    action: String,
    #[serde(default)]
    ms: Option<serde_json::Value>,
    #[serde(default)]
    on: Option<bool>,
}

/// Parse tin `media.<name>`. `value` là toàn bộ object JSON, bao gồm trường `"t"`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<MediaIn, ProtocolError> {
    match name {
        "control" => parse_control(value),
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}

fn parse_control(value: &serde_json::Value) -> Result<MediaIn, ProtocolError> {
    let wire: WireControl =
        serde_json::from_value(value.clone()).map_err(|e| ProtocolError::Invalid(e.to_string()))?;
    let action = match wire.action.as_str() {
        "play" => ControlAction::Play,
        "pause" => ControlAction::Pause,
        "play_pause" => ControlAction::PlayPause,
        "next" => ControlAction::Next,
        "prev" => ControlAction::Prev,
        "seek" => {
            let Some(ms_val) = wire.ms else {
                return Err(ProtocolError::Invalid(
                    "media.control action `seek` requires `ms`".into(),
                ));
            };
            let ms = parse_seek_ms(&ms_val)?;
            ControlAction::Seek { ms }
        }
        "shuffle" => {
            let Some(on) = wire.on else {
                return Err(ProtocolError::Invalid(
                    "media.control action `shuffle` requires `on`".into(),
                ));
            };
            ControlAction::Shuffle { on }
        }
        other => {
            return Err(ProtocolError::Invalid(format!(
                "unknown media.control action `{other}`"
            )));
        }
    };
    Ok(MediaIn::Control(action))
}

fn parse_seek_ms(val: &serde_json::Value) -> Result<u64, ProtocolError> {
    if let Some(ms) = val.as_u64() {
        return Ok(ms);
    }
    if let Some(signed) = val.as_i64()
        && signed < 0
    {
        return Err(ProtocolError::Semantic(format!(
            "media.control `seek` ms must be non-negative, got {signed}"
        )));
    }
    Err(ProtocolError::Invalid(
        "media.control `seek` requires non-negative integer `ms`".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::{FeatureIn, FeatureOut};
    use crate::protocol::{Inbound, encode_feature_line, parse_line};

    fn parse_media(line: &str) -> Result<MediaIn, ProtocolError> {
        match parse_line(line)? {
            Inbound::Feature(FeatureIn::Media(m)) => Ok(m),
            other => panic!("không phải tin media: {other:?}"),
        }
    }

    #[test]
    fn parses_every_control_action() {
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"play"}"#),
            Ok(MediaIn::Control(ControlAction::Play))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"pause"}"#),
            Ok(MediaIn::Control(ControlAction::Pause))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"play_pause"}"#),
            Ok(MediaIn::Control(ControlAction::PlayPause))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"next"}"#),
            Ok(MediaIn::Control(ControlAction::Next))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"prev"}"#),
            Ok(MediaIn::Control(ControlAction::Prev))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"seek","ms":90000}"#),
            Ok(MediaIn::Control(ControlAction::Seek { ms: 90_000 }))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"shuffle","on":true}"#),
            Ok(MediaIn::Control(ControlAction::Shuffle { on: true }))
        );
        assert_eq!(
            parse_media(r#"{"t":"media.control","action":"shuffle","on":false}"#),
            Ok(MediaIn::Control(ControlAction::Shuffle { on: false }))
        );
    }

    #[test]
    fn rejects_invalid_control_payloads() {
        let missing_ms = parse_media(r#"{"t":"media.control","action":"seek"}"#).unwrap_err();
        assert!(matches!(missing_ms, ProtocolError::Invalid(_)), "{missing_ms}");

        let negative_ms =
            parse_media(r#"{"t":"media.control","action":"seek","ms":-5}"#).unwrap_err();
        assert!(matches!(negative_ms, ProtocolError::Semantic(_)), "{negative_ms}");

        let float_ms =
            parse_media(r#"{"t":"media.control","action":"seek","ms":12.5}"#).unwrap_err();
        assert!(matches!(float_ms, ProtocolError::Invalid(_)), "{float_ms}");

        let missing_on = parse_media(r#"{"t":"media.control","action":"shuffle"}"#).unwrap_err();
        assert!(matches!(missing_on, ProtocolError::Invalid(_)), "{missing_on}");

        let wrong_on =
            parse_media(r#"{"t":"media.control","action":"shuffle","on":"yes"}"#).unwrap_err();
        assert!(matches!(wrong_on, ProtocolError::Invalid(_)), "{wrong_on}");

        let unknown_action =
            parse_media(r#"{"t":"media.control","action":"repeat"}"#).unwrap_err();
        assert!(matches!(unknown_action, ProtocolError::Invalid(_)));
        assert!(
            unknown_action.to_string().contains("media"),
            "lỗi action lạ phải nhắc tới `media`: {unknown_action}"
        );

        let missing_action = parse_media(r#"{"t":"media.control"}"#).unwrap_err();
        assert!(matches!(missing_action, ProtocolError::Invalid(_)));

        let unknown_msg = parse_media(r#"{"t":"media.unknown"}"#).unwrap_err();
        assert_eq!(
            unknown_msg,
            ProtocolError::unknown_message("media", "unknown")
        );
    }

    #[test]
    fn encodes_empty_and_active_state_as_single_line_json() {
        let empty_line = encode_feature_line(&FeatureOut::Media(MediaOut::empty()));
        assert!(empty_line.ends_with('\n') && empty_line.matches('\n').count() == 1);
        let empty_val: serde_json::Value = serde_json::from_str(empty_line.trim_end()).unwrap();
        assert_eq!(
            empty_val,
            serde_json::json!({"t": "media.state", "player": null})
        );

        let active = MediaOut::State {
            player: Some("firefox.instance_1_23".into()),
            info: Some(MediaStateWire {
                status: PlaybackStatus::Playing,
                title: "Bài hát".into(),
                artist: "Nghệ sĩ".into(),
                album: "Album".into(),
                art: Some("/home/u/.cache/nusa-island/art/abc".into()),
                length_ms: Some(215_000),
                position_ms: 70_000,
                at_ms: 123_456_789,
                rate: 1.0,
                can: CanControls {
                    play: true,
                    pause: true,
                    next: true,
                    prev: true,
                    seek: true,
                    shuffle: false,
                },
                shuffle: false,
            }),
        };
        let active_line = encode_feature_line(&FeatureOut::Media(active));
        assert!(active_line.ends_with('\n') && active_line.matches('\n').count() == 1);
        let active_val: serde_json::Value = serde_json::from_str(active_line.trim_end()).unwrap();
        assert_eq!(
            active_val,
            serde_json::json!({
                "t": "media.state",
                "player": "firefox.instance_1_23",
                "status": "playing",
                "title": "Bài hát",
                "artist": "Nghệ sĩ",
                "album": "Album",
                "art": "/home/u/.cache/nusa-island/art/abc",
                "length_ms": 215000,
                "position_ms": 70000,
                "at_ms": 123456789,
                "rate": 1.0,
                "can": {
                    "play": true,
                    "pause": true,
                    "next": true,
                    "prev": true,
                    "seek": true,
                    "shuffle": false
                },
                "shuffle": false
            })
        );
    }

    #[test]
    fn docs_protocol_media_examples_match_parser_and_schema() {
        let doc = include_str!("../../../../../docs/protocol.md");
        let media_section = doc
            .split("## media (Mốc 2)")
            .nth(1)
            .and_then(|s| s.split("\n---").next())
            .expect("docs/protocol.md phải có mục media");

        let mut json_lines = Vec::new();
        let mut in_json_fence = false;
        for line in media_section.lines() {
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
        assert!(
            json_lines.len() >= 5,
            "phải có đủ mẫu media.control và media.state trong docs/protocol.md"
        );

        let mut saw_control = 0usize;
        let mut saw_active_state = false;
        let mut saw_empty_state = false;
        for raw in json_lines {
            let val: serde_json::Value = serde_json::from_str(raw).expect("JSON mẫu hợp lệ");
            match val.get("t").and_then(serde_json::Value::as_str) {
                Some("media.control") => {
                    assert!(parse_line(raw).is_ok(), "không parse được mẫu: {raw}");
                    saw_control += 1;
                }
                Some("media.state") => {
                    if val.get("player").is_some_and(serde_json::Value::is_null) {
                        let encoded: serde_json::Value = serde_json::from_str(
                            encode_feature_line(&FeatureOut::Media(MediaOut::empty())).trim_end(),
                        )
                        .unwrap();
                        assert_eq!(val, encoded);
                        saw_empty_state = true;
                    } else {
                        let sample = MediaOut::State {
                            player: Some("firefox.instance_1_23".into()),
                            info: Some(MediaStateWire {
                                status: PlaybackStatus::Playing,
                                title: "…".into(),
                                artist: "…".into(),
                                album: "…".into(),
                                art: Some("/home/…/.cache/nusa-island/art/<sha256>".into()),
                                length_ms: Some(215_000),
                                position_ms: 70_000,
                                at_ms: 123_456_789,
                                rate: 1.0,
                                can: CanControls {
                                    play: true,
                                    pause: true,
                                    next: true,
                                    prev: true,
                                    seek: true,
                                    shuffle: false,
                                },
                                shuffle: false,
                            }),
                        };
                        let encoded: serde_json::Value = serde_json::from_str(
                            encode_feature_line(&FeatureOut::Media(sample)).trim_end(),
                        )
                        .unwrap();
                        assert_eq!(val, encoded);
                        saw_active_state = true;
                    }
                }
                other => panic!("tin lạ trong mục media của docs/protocol.md: {other:?}"),
            }
        }
        assert_eq!(saw_control, 3);
        assert!(saw_active_state);
        assert!(saw_empty_state);
    }
}
