//! Tin `calendar.*` (Mốc 6a): cấu hình đồng bộ/hẹn giờ, điều khiển Pomodoro, thêm/xoá sự kiện cục bộ
//! và phát trạng thái timer / hoàn tất ra extension (và Lock screen qua `WATCHES = ['media', 'calendar']`).

use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::ProtocolError;

pub const MIN_FOCUS_MIN: u16 = 5;
pub const MAX_FOCUS_MIN: u16 = 60;
pub const DEFAULT_FOCUS_MIN: u16 = 25;
pub const MIN_BREAK_MIN: u16 = 1;
pub const MAX_BREAK_MIN: u16 = 30;
pub const DEFAULT_BREAK_MIN: u16 = 5;
pub const MAX_EVENT_TITLE_CHARS: usize = 200;

/// Hành động điều khiển đồng hồ Pomodoro từ extension hoặc Lock screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerAction {
    Start,
    Pause,
    Resume,
    Reset,
}

/// Pha hoạt động hiện tại của đồng hồ Pomodoro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerPhase {
    Idle,
    Running,
    Paused,
}

/// Chế độ hiện tại của đồng hồ Pomodoro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerMode {
    Focus,
    Break,
}

/// Tin từ extension gửi vào feature `calendar`.
#[derive(Debug, Clone, PartialEq)]
pub enum CalendarIn {
    Config {
        sync_eds: bool,
        focus_min: u16,
        break_min: u16,
        sound: bool,
    },
    TimerCmd {
        action: TimerAction,
    },
    AddEvent {
        title: String,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
    },
    DeleteEvent {
        id: i64,
    },
}

/// Tin từ feature `calendar` gửi ra extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "t")]
pub enum CalendarOut {
    #[serde(rename = "calendar.timer_state")]
    TimerState {
        phase: TimerPhase,
        mode: TimerMode,
        total_ms: u64,
        remaining_ms: u64,
        at_ms: i64,
    },
    #[serde(rename = "calendar.timer_done")]
    TimerDone { mode: TimerMode, play_sound: bool },
}

#[derive(Deserialize)]
struct WireConfig {
    sync_eds: bool,
    focus_min: u16,
    break_min: u16,
    sound: bool,
}

#[derive(Deserialize)]
struct WireTimerCmd {
    action: TimerAction,
}

#[derive(Deserialize)]
struct WireAddEvent {
    title: String,
    start_ts: i64,
    end_ts: i64,
    all_day: bool,
}

#[derive(Deserialize)]
struct WireDeleteEvent {
    id: i64,
}

/// Parse tin `calendar.<name>`. `value` là cả object JSON, kể cả trường `t`.
pub fn parse(name: &str, value: &serde_json::Value) -> Result<CalendarIn, ProtocolError> {
    match name {
        "config" => {
            let wire: WireConfig = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if !(MIN_FOCUS_MIN..=MAX_FOCUS_MIN).contains(&wire.focus_min) {
                return Err(ProtocolError::Semantic(format!(
                    "calendar.config `focus_min` ({}) must be in {MIN_FOCUS_MIN}..={MAX_FOCUS_MIN}",
                    wire.focus_min
                )));
            }
            if !(MIN_BREAK_MIN..=MAX_BREAK_MIN).contains(&wire.break_min) {
                return Err(ProtocolError::Semantic(format!(
                    "calendar.config `break_min` ({}) must be in {MIN_BREAK_MIN}..={MAX_BREAK_MIN}",
                    wire.break_min
                )));
            }
            Ok(CalendarIn::Config {
                sync_eds: wire.sync_eds,
                focus_min: wire.focus_min,
                break_min: wire.break_min,
                sound: wire.sound,
            })
        }
        "timer_cmd" => {
            let wire: WireTimerCmd = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            Ok(CalendarIn::TimerCmd {
                action: wire.action,
            })
        }
        "add_event" => {
            let wire: WireAddEvent = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            let trimmed = wire.title.trim();
            if trimmed.is_empty() {
                return Err(ProtocolError::Semantic(
                    "calendar.add_event `title` must not be empty".to_owned(),
                ));
            }
            if trimmed.chars().count() > MAX_EVENT_TITLE_CHARS {
                return Err(ProtocolError::Semantic(format!(
                    "calendar.add_event `title` exceeds {MAX_EVENT_TITLE_CHARS} chars"
                )));
            }
            if wire.end_ts < wire.start_ts {
                return Err(ProtocolError::Semantic(
                    "calendar.add_event `end_ts` must be >= `start_ts`".to_owned(),
                ));
            }
            Ok(CalendarIn::AddEvent {
                title: trimmed.to_owned(),
                start_ts: wire.start_ts,
                end_ts: wire.end_ts,
                all_day: wire.all_day,
            })
        }
        "delete_event" => {
            let wire: WireDeleteEvent = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            if wire.id <= 0 {
                return Err(ProtocolError::Semantic(
                    "calendar.delete_event `id` must be positive".to_owned(),
                ));
            }
            Ok(CalendarIn::DeleteEvent { id: wire.id })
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
    fn parses_config_bounds_and_rejects_out_of_range() {
        for (focus, brk, sync, sound) in [
            (MIN_FOCUS_MIN, MIN_BREAK_MIN, false, false),
            (DEFAULT_FOCUS_MIN, DEFAULT_BREAK_MIN, true, true),
            (MAX_FOCUS_MIN, MAX_BREAK_MIN, true, false),
        ] {
            let line = format!(
                r#"{{"t":"calendar.config","sync_eds":{sync},"focus_min":{focus},"break_min":{brk},"sound":{sound}}}"#
            );
            assert_eq!(
                parse_line(&line).unwrap(),
                Inbound::Feature(FeatureIn::Calendar(CalendarIn::Config {
                    sync_eds: sync,
                    focus_min: focus,
                    break_min: brk,
                    sound,
                }))
            );
        }

        for bad_focus in [0, 4, 61, 120] {
            let line = format!(
                r#"{{"t":"calendar.config","sync_eds":true,"focus_min":{bad_focus},"break_min":5,"sound":true}}"#
            );
            assert!(
                matches!(parse_line(&line).unwrap_err(), ProtocolError::Semantic(_)),
                "focus={bad_focus}"
            );
        }

        for bad_break in [0, 31, 99] {
            let line = format!(
                r#"{{"t":"calendar.config","sync_eds":true,"focus_min":25,"break_min":{bad_break},"sound":true}}"#
            );
            assert!(
                matches!(parse_line(&line).unwrap_err(), ProtocolError::Semantic(_)),
                "break={bad_break}"
            );
        }

        assert!(matches!(
            parse_line(r#"{"t":"calendar.config","sync_eds":true}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
        assert!(matches!(
            parse_line(
                r#"{"t":"calendar.config","sync_eds":"yes","focus_min":25,"break_min":5,"sound":true}"#
            )
            .unwrap_err(),
            ProtocolError::Invalid(_)
        ));
    }

    #[test]
    fn parses_timer_cmd_actions_and_rejects_invalid() {
        for (raw, expected) in [
            ("start", TimerAction::Start),
            ("pause", TimerAction::Pause),
            ("resume", TimerAction::Resume),
            ("reset", TimerAction::Reset),
        ] {
            let line = format!(r#"{{"t":"calendar.timer_cmd","action":"{raw}"}}"#);
            assert_eq!(
                parse_line(&line).unwrap(),
                Inbound::Feature(FeatureIn::Calendar(CalendarIn::TimerCmd {
                    action: expected
                }))
            );
        }

        assert!(matches!(
            parse_line(r#"{"t":"calendar.timer_cmd","action":"skip"}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"calendar.timer_cmd"}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
    }

    #[test]
    fn parses_add_and_delete_event_with_validation() {
        let line = r#"{"t":"calendar.add_event","title":"  Họp nhóm sáng  ","start_ts":1000,"end_ts":1000,"all_day":true}"#;
        assert_eq!(
            parse_line(line).unwrap(),
            Inbound::Feature(FeatureIn::Calendar(CalendarIn::AddEvent {
                title: "Họp nhóm sáng".to_owned(),
                start_ts: 1000,
                end_ts: 1000,
                all_day: true,
            }))
        );

        let exact_200 = "á".repeat(MAX_EVENT_TITLE_CHARS);
        let line_200 = serde_json::json!({
            "t": "calendar.add_event",
            "title": exact_200,
            "start_ts": 100,
            "end_ts": 200,
            "all_day": false,
        })
        .to_string();
        assert!(parse_line(&line_200).is_ok());

        // Tiêu đề rỗng / khoảng trắng / quá 200 ký tự / end_ts < start_ts đều bị từ chối.
        assert!(matches!(
            parse_line(r#"{"t":"calendar.add_event","title":"   ","start_ts":1,"end_ts":2,"all_day":false}"#).unwrap_err(),
            ProtocolError::Semantic(_)
        ));
        let over_200 = "a".repeat(MAX_EVENT_TITLE_CHARS + 1);
        let line_over = serde_json::json!({
            "t": "calendar.add_event",
            "title": over_200,
            "start_ts": 1,
            "end_ts": 2,
            "all_day": false,
        })
        .to_string();
        assert!(matches!(
            parse_line(&line_over).unwrap_err(),
            ProtocolError::Semantic(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"calendar.add_event","title":"Bad","start_ts":200,"end_ts":100,"all_day":false}"#).unwrap_err(),
            ProtocolError::Semantic(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"calendar.add_event","title":123,"start_ts":1,"end_ts":2,"all_day":false}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));

        assert_eq!(
            parse_line(r#"{"t":"calendar.delete_event","id":42}"#).unwrap(),
            Inbound::Feature(FeatureIn::Calendar(CalendarIn::DeleteEvent { id: 42 }))
        );
        assert!(matches!(
            parse_line(r#"{"t":"calendar.delete_event","id":0}"#).unwrap_err(),
            ProtocolError::Semantic(_)
        ));
        assert!(matches!(
            parse_line(r#"{"t":"calendar.delete_event","id":"x"}"#).unwrap_err(),
            ProtocolError::Invalid(_)
        ));
    }

    #[test]
    fn encodes_timer_state_and_timer_done_and_rejects_unknown() {
        let err = parse_line(r#"{"t":"calendar.unknown"}"#).unwrap_err();
        assert_eq!(err, ProtocolError::unknown_message("calendar", "unknown"));

        let state_line = encode_feature_line(&FeatureOut::Calendar(CalendarOut::TimerState {
            phase: TimerPhase::Running,
            mode: TimerMode::Focus,
            total_ms: 1_500_000,
            remaining_ms: 1_495_000,
            at_ms: 123_456,
        }));
        let state_json: serde_json::Value = serde_json::from_str(state_line.trim_end()).unwrap();
        assert_eq!(
            state_json,
            serde_json::json!({
                "t": "calendar.timer_state",
                "phase": "running",
                "mode": "focus",
                "total_ms": 1_500_000,
                "remaining_ms": 1_495_000,
                "at_ms": 123_456,
            })
        );

        let done_line = encode_feature_line(&FeatureOut::Calendar(CalendarOut::TimerDone {
            mode: TimerMode::Break,
            play_sound: true,
        }));
        let done_json: serde_json::Value = serde_json::from_str(done_line.trim_end()).unwrap();
        assert_eq!(
            done_json,
            serde_json::json!({
                "t": "calendar.timer_done",
                "mode": "break",
                "play_sound": true,
            })
        );
    }
}
