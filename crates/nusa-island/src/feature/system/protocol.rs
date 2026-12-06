//! Giao thức tin `system.*` giữa extension và tiến trình Rust (Mốc 3).
//!
//! Bảng tin chi tiết: `docs/protocol.md` mục `## system (Mốc 3)`.

use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::ProtocolError;

/// Giới hạn trên hợp lệ cho mức âm lượng / độ sáng (cho phép khuếch đại tới 150%).
pub const MAX_LEVEL: f64 = 1.5;

/// Loại OSD hệ thống do extension chuyển từ GNOME Shell sang.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdKind {
    Volume,
    Mic,
    Brightness,
}

/// Thông tin một nút âm thanh (loa chính hoặc stream ứng dụng) từ `Gvc`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AudioNode {
    pub id: u32,
    pub name: String,
    pub volume: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub icon: Option<String>,
}

/// Thông tin một thiết bị đầu ra âm thanh từ `Gvc` (`get_sinks()` + `lookup_device_from_stream()`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AudioOutput {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub active: bool,
}

/// Tin từ extension gửi vào feature `system`.
#[derive(Debug, Clone, PartialEq)]
pub enum SystemIn {
    Osd {
        kind: OsdKind,
        level: f64,
        muted: bool,
        icon: Option<String>,
        label: Option<String>,
    },
    AudioState {
        master: Option<AudioNode>,
        apps: Vec<AudioNode>,
        outputs: Vec<AudioOutput>,
    },
}

/// Lệnh điều khiển âm thanh gửi từ Rust sang extension `Gvc`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AudioCmd {
    SetVolume { volume: f64 },
    SetMute { muted: bool },
    SetStreamVolume { id: u32, volume: f64 },
    SetStreamMute { id: u32, muted: bool },
    SetOutput { id: u32 },
}

/// Tin từ feature `system` gửi ra extension. Mỗi variant tự mang trường `"t"`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum SystemOut {
    #[serde(rename = "system.audio_cmd")]
    AudioCmd {
        #[serde(flatten)]
        cmd: AudioCmd,
    },
}

impl SystemOut {
    /// Tạo tin đổi âm lượng loa chính.
    pub fn set_volume(volume: f64) -> Self {
        Self::AudioCmd {
            cmd: AudioCmd::SetVolume { volume },
        }
    }

    /// Tạo tin tắt/bật tiếng loa chính.
    pub fn set_mute(muted: bool) -> Self {
        Self::AudioCmd {
            cmd: AudioCmd::SetMute { muted },
        }
    }

    /// Tạo tin đổi âm lượng một stream ứng dụng.
    pub fn set_stream_volume(id: u32, volume: f64) -> Self {
        Self::AudioCmd {
            cmd: AudioCmd::SetStreamVolume { id, volume },
        }
    }

    /// Tạo tin tắt/bật tiếng một stream ứng dụng.
    pub fn set_stream_mute(id: u32, muted: bool) -> Self {
        Self::AudioCmd {
            cmd: AudioCmd::SetStreamMute { id, muted },
        }
    }

    /// Tạo tin chọn thiết bị đầu ra âm thanh mặc định theo `id`.
    pub fn set_output(id: u32) -> Self {
        Self::AudioCmd {
            cmd: AudioCmd::SetOutput { id },
        }
    }
}

#[derive(Deserialize)]
struct WireOsd {
    kind: OsdKind,
    level: f64,
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
struct WireAudioState {
    #[serde(default)]
    master: Option<AudioNode>,
    #[serde(default)]
    apps: Vec<AudioNode>,
    #[serde(default)]
    outputs: Vec<AudioOutput>,
}

/// Parse tin `system.<name>`. `value` là cả object JSON, kể cả trường `"t"`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<SystemIn, ProtocolError> {
    match name {
        "osd" => {
            let wire: WireOsd = from_value(value)?;
            let level = validate_level("osd.level", wire.level)?;
            Ok(SystemIn::Osd {
                kind: wire.kind,
                level,
                muted: wire.muted,
                icon: wire.icon,
                label: wire.label,
            })
        }
        "audio_state" => {
            let wire: WireAudioState = from_value(value)?;
            if let Some(ref master) = wire.master {
                validate_level("audio_state.master.volume", master.volume)?;
            }
            for app in &wire.apps {
                validate_level("audio_state.apps[].volume", app.volume)?;
            }
            Ok(SystemIn::AudioState {
                master: wire.master,
                apps: wire.apps,
                outputs: wire.outputs,
            })
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}

fn from_value<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
) -> Result<T, ProtocolError> {
    T::deserialize(value).map_err(|e| ProtocolError::Invalid(e.to_string()))
}

/// Kiểm tra giá trị mức/âm lượng phải hữu hạn và nằm trong `[0.0, 1.5]`.
pub(super) fn validate_level(field: &str, level: f64) -> Result<f64, ProtocolError> {
    if !level.is_finite() || !(0.0..=MAX_LEVEL).contains(&level) {
        return Err(ProtocolError::Semantic(format!(
            "system {field} must be finite in [0.0, {MAX_LEVEL}], got {level}"
        )));
    }
    Ok(level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::{FeatureIn, FeatureOut};
    use crate::protocol::{Inbound, encode_feature_line, parse_line};

    fn parse_system(line: &str) -> Result<SystemIn, ProtocolError> {
        match parse_line(line)? {
            Inbound::Feature(FeatureIn::System(msg)) => Ok(msg),
            other => panic!("không phải tin system: {other:?}"),
        }
    }

    #[test]
    fn parses_osd_for_all_valid_kinds_and_defaults() {
        assert_eq!(
            parse_system(
                r#"{"t":"system.osd","kind":"volume","level":0.65,"muted":false,"icon":"audio-volume-medium-symbolic","label":"Headphones"}"#
            ),
            Ok(SystemIn::Osd {
                kind: OsdKind::Volume,
                level: 0.65,
                muted: false,
                icon: Some("audio-volume-medium-symbolic".into()),
                label: Some("Headphones".into()),
            })
        );
        assert_eq!(
            parse_system(r#"{"t":"system.osd","kind":"mic","level":0.0,"muted":true}"#),
            Ok(SystemIn::Osd {
                kind: OsdKind::Mic,
                level: 0.0,
                muted: true,
                icon: None,
                label: None,
            })
        );
        assert_eq!(
            parse_system(r#"{"t":"system.osd","kind":"brightness","level":1.5}"#),
            Ok(SystemIn::Osd {
                kind: OsdKind::Brightness,
                level: 1.5,
                muted: false,
                icon: None,
                label: None,
            })
        );
    }

    #[test]
    fn parses_audio_state_with_master_apps_and_null_master() {
        let msg = parse_system(
            r#"{"t":"system.audio_state","master":{"id":1,"name":"Speakers","volume":0.65,"muted":false,"icon":"audio-volume-medium-symbolic"},"apps":[{"id":12,"name":"Firefox","volume":1.25,"muted":true,"icon":"firefox"}],"outputs":[{"id":1,"name":"Speakers","origin":"Built-in Audio","icon":"audio-speakers-symbolic","active":true},{"id":2,"name":"Headphones"}]}"#,
        )
        .unwrap();
        assert_eq!(
            msg,
            SystemIn::AudioState {
                master: Some(AudioNode {
                    id: 1,
                    name: "Speakers".into(),
                    volume: 0.65,
                    muted: false,
                    icon: Some("audio-volume-medium-symbolic".into()),
                }),
                apps: vec![AudioNode {
                    id: 12,
                    name: "Firefox".into(),
                    volume: 1.25,
                    muted: true,
                    icon: Some("firefox".into()),
                }],
                outputs: vec![
                    AudioOutput {
                        id: 1,
                        name: "Speakers".into(),
                        origin: Some("Built-in Audio".into()),
                        icon: Some("audio-speakers-symbolic".into()),
                        active: true,
                    },
                    AudioOutput {
                        id: 2,
                        name: "Headphones".into(),
                        origin: None,
                        icon: None,
                        active: false,
                    },
                ],
            }
        );

        // JSON cũ không có `outputs` vẫn parse thành công với `outputs: []`.
        assert_eq!(
            parse_system(r#"{"t":"system.audio_state","master":null,"apps":[]}"#),
            Ok(SystemIn::AudioState {
                master: None,
                apps: vec![],
                outputs: vec![],
            })
        );
        assert_eq!(
            parse_system(r#"{"t":"system.audio_state","extra":1}"#),
            Ok(SystemIn::AudioState {
                master: None,
                apps: vec![],
                outputs: vec![],
            })
        );
    }

    #[test]
    fn rejects_invalid_and_out_of_range_messages() {
        assert!(matches!(
            parse_system(r#"{"t":"system.osd","kind":"wacom","level":0.5}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_system(r#"{"t":"system.osd","kind":"volume"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_system(r#"{"t":"system.osd","kind":"volume","level":-0.01}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_system(r#"{"t":"system.osd","kind":"volume","level":1.51}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            validate_level("osd.level", f64::NAN),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            validate_level("osd.level", f64::INFINITY),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_system(
                r#"{"t":"system.audio_state","master":{"id":1,"name":"Speakers","volume":1.6,"muted":false},"apps":[]}"#
            ),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_system(
                r#"{"t":"system.audio_state","master":null,"apps":[{"id":2,"name":"Bad","volume":-0.1,"muted":false}]}"#
            ),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_system(r#"{"t":"system.audio_state","master":null,"apps":null}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_system(r#"{"t":"system.audio_state","master":null,"apps":[],"outputs":null}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert_eq!(
            parse_system(r#"{"t":"system.unknown"}"#),
            Err(ProtocolError::unknown_message("system", "unknown"))
        );
    }

    #[test]
    fn encodes_all_audio_cmds_matching_wire_format() {
        let cases = [
            (
                SystemOut::set_volume(0.5),
                serde_json::json!({"t":"system.audio_cmd","cmd":"set_volume","volume":0.5}),
            ),
            (
                SystemOut::set_mute(true),
                serde_json::json!({"t":"system.audio_cmd","cmd":"set_mute","muted":true}),
            ),
            (
                SystemOut::set_stream_volume(12, 0.7),
                serde_json::json!({"t":"system.audio_cmd","cmd":"set_stream_volume","id":12,"volume":0.7}),
            ),
            (
                SystemOut::set_stream_mute(12, true),
                serde_json::json!({"t":"system.audio_cmd","cmd":"set_stream_mute","id":12,"muted":true}),
            ),
            (
                SystemOut::set_output(2),
                serde_json::json!({"t":"system.audio_cmd","cmd":"set_output","id":2}),
            ),
        ];

        for (out, expected) in cases {
            let line = encode_feature_line(&FeatureOut::System(out));
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
            let actual: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
            assert_eq!(actual, expected);
        }
    }
}
