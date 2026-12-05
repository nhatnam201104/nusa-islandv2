//! Tin `demo.*` (nền chung Q5, T9): chỉ bản debug, chỉ khi `NUSA_DEMO=1`.

use serde::Deserialize;

use super::PREFIX;
use crate::feature::{FeatureIn, HomeSlot};
use crate::metrics::View;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum DemoIn {
    /// `demo.activity {kind?: "long", on}`: activity kéo dài do `Demo` giữ.
    Activity { on: bool },
    /// `demo.show {view}`: xin đổi màn qua `Ports::select`.
    Show { view: View },
    /// `demo.fill {slot, on?}`: điền hoặc xoá (`on: false`) một ô trên màn home (T7/T9).
    Fill { slot: HomeSlot, on: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum DemoShortIn {
    /// `demo.activity {kind: "short", on, ms}` (hoặc kèm `ms`): activity ngắn do `DemoShort` giữ,
    /// tách chủ với `Demo` để kiểm luật ngắn đè dài trên `ActivityBoard`.
    Activity { on: bool, ms: u32 },
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum WireActivityKind {
    Long,
    Short,
}

#[derive(Deserialize)]
struct WireActivity {
    #[serde(default)]
    kind: Option<WireActivityKind>,
    on: bool,
    #[serde(default)]
    ms: Option<u32>,
}

#[derive(Deserialize)]
struct WireShow {
    view: String,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct WireFill {
    slot: String,
    #[serde(default = "default_true")]
    on: bool,
}

pub fn parse(name: &str, value: &serde_json::Value) -> Result<FeatureIn, ProtocolError> {
    match name {
        "activity" => parse_activity(from_value(value)?),
        "show" => {
            let w: WireShow = from_value(value)?;
            View::from_name(&w.view)
                .map(|view| FeatureIn::Demo(DemoIn::Show { view }))
                .ok_or_else(|| ProtocolError::Semantic(format!("unknown view `{}`", w.view)))
        }
        "fill" => {
            let w: WireFill = from_value(value)?;
            HomeSlot::from_name(&w.slot)
                .map(|slot| FeatureIn::Demo(DemoIn::Fill { slot, on: w.on }))
                .ok_or_else(|| ProtocolError::Semantic(format!("unknown slot `{}`", w.slot)))
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}

fn parse_activity(w: WireActivity) -> Result<FeatureIn, ProtocolError> {
    match (w.kind, w.on, w.ms) {
        (Some(WireActivityKind::Short), true, Some(ms)) | (None, true, Some(ms)) => {
            Ok(FeatureIn::DemoShort(DemoShortIn::Activity { on: true, ms }))
        }
        (Some(WireActivityKind::Short), true, None) => Err(ProtocolError::Invalid(
            "short demo.activity requires `ms`".into(),
        )),
        (Some(WireActivityKind::Short), false, _) | (None, false, Some(_)) => Ok(
            FeatureIn::DemoShort(DemoShortIn::Activity { on: false, ms: 0 }),
        ),
        (Some(WireActivityKind::Long), on, _) | (None, on, None) => {
            Ok(FeatureIn::Demo(DemoIn::Activity { on }))
        }
    }
}

fn from_value<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
) -> Result<T, ProtocolError> {
    T::deserialize(value).map_err(|e| ProtocolError::Invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Inbound, parse_line};

    fn parse_demo(line: &str) -> Result<FeatureIn, ProtocolError> {
        match parse_line(line)? {
            Inbound::Feature(m) => Ok(m),
            other => panic!("not a feature message: {other:?}"),
        }
    }

    #[test]
    fn parses_long_and_short_activity() {
        assert_eq!(
            parse_demo(r#"{"t":"demo.activity","on":true}"#),
            Ok(FeatureIn::Demo(DemoIn::Activity { on: true }))
        );
        assert_eq!(
            parse_demo(r#"{"t":"demo.activity","kind":"long","on":false}"#),
            Ok(FeatureIn::Demo(DemoIn::Activity { on: false }))
        );
        assert_eq!(
            parse_demo(r#"{"t":"demo.activity","on":true,"ms":1500}"#),
            Ok(FeatureIn::DemoShort(DemoShortIn::Activity {
                on: true,
                ms: 1500
            }))
        );
        assert_eq!(
            parse_demo(r#"{"t":"demo.activity","kind":"short","on":true,"ms":1500}"#),
            Ok(FeatureIn::DemoShort(DemoShortIn::Activity {
                on: true,
                ms: 1500
            }))
        );
        assert_eq!(
            parse_demo(r#"{"t":"demo.activity","kind":"short","on":false}"#),
            Ok(FeatureIn::DemoShort(DemoShortIn::Activity {
                on: false,
                ms: 0
            }))
        );
    }

    #[test]
    fn parses_show_with_a_known_view() {
        assert_eq!(
            parse_demo(r#"{"t":"demo.show","view":"demo"}"#),
            Ok(FeatureIn::Demo(DemoIn::Show { view: View::Demo }))
        );
    }

    #[test]
    fn parses_fill_with_default_and_explicit_on() {
        assert_eq!(
            parse_demo(r#"{"t":"demo.fill","slot":"media"}"#),
            Ok(FeatureIn::Demo(DemoIn::Fill {
                slot: HomeSlot::Media,
                on: true
            }))
        );
        assert_eq!(
            parse_demo(r#"{"t":"demo.fill","slot":"week","on":false}"#),
            Ok(FeatureIn::Demo(DemoIn::Fill {
                slot: HomeSlot::Week,
                on: false
            }))
        );
    }

    #[test]
    fn rejects_bad_demo_messages() {
        assert!(matches!(
            parse_demo(r#"{"t":"demo.show","view":"nope"}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_demo(r#"{"t":"demo.fill","slot":"nope"}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            parse_demo(r#"{"t":"demo.activity"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_demo(r#"{"t":"demo.activity","kind":"short","on":true}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            parse_demo(r#"{"t":"demo.activity","on":true,"ms":-1}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert_eq!(
            parse_demo(r#"{"t":"demo.x"}"#),
            Err(ProtocolError::unknown_message("demo", "x"))
        );
    }
}
