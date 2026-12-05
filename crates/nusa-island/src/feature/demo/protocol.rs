//! Tin `demo.*` (nền chung Q5, T9): chỉ bản debug, chỉ khi `NUSA_DEMO=1`.

use serde::Deserialize;

use super::PREFIX;
use crate::feature::HomeSlot;
use crate::metrics::View;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum DemoIn {
    /// `demo.activity {on, ms?}`: có `ms` thì là loại ngắn, không có thì loại dài.
    Activity { on: bool, ms: Option<u32> },
    /// `demo.show {view}`: xin đổi màn qua `Ports::select`.
    Show { view: View },
    /// `demo.fill {slot, on?}`: điền hoặc xoá (`on: false`) một ô trên màn home (T7/T9).
    Fill { slot: HomeSlot, on: bool },
}

#[derive(Deserialize)]
struct WireActivity {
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

pub fn parse(name: &str, value: &serde_json::Value) -> Result<DemoIn, ProtocolError> {
    match name {
        "activity" => {
            let w: WireActivity = from_value(value)?;
            Ok(DemoIn::Activity { on: w.on, ms: w.ms })
        }
        "show" => {
            let w: WireShow = from_value(value)?;
            View::from_name(&w.view)
                .map(|view| DemoIn::Show { view })
                .ok_or_else(|| ProtocolError::Semantic(format!("unknown view `{}`", w.view)))
        }
        "fill" => {
            let w: WireFill = from_value(value)?;
            HomeSlot::from_name(&w.slot)
                .map(|slot| DemoIn::Fill { slot, on: w.on })
                .ok_or_else(|| ProtocolError::Semantic(format!("unknown slot `{}`", w.slot)))
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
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
    use crate::feature::FeatureIn;
    use crate::protocol::{Inbound, parse_line};

    fn demo(line: &str) -> Result<DemoIn, ProtocolError> {
        match parse_line(line)? {
            Inbound::Feature(FeatureIn::Demo(m)) => Ok(m),
            other => panic!("not a demo message: {other:?}"),
        }
    }

    #[test]
    fn parses_long_and_short_activity() {
        assert_eq!(
            demo(r#"{"t":"demo.activity","on":true}"#),
            Ok(DemoIn::Activity { on: true, ms: None })
        );
        assert_eq!(
            demo(r#"{"t":"demo.activity","on":true,"ms":1500}"#),
            Ok(DemoIn::Activity {
                on: true,
                ms: Some(1500)
            })
        );
    }

    #[test]
    fn parses_show_with_a_known_view() {
        assert_eq!(
            demo(r#"{"t":"demo.show","view":"demo"}"#),
            Ok(DemoIn::Show { view: View::Demo })
        );
    }

    #[test]
    fn parses_fill_with_default_and_explicit_on() {
        assert_eq!(
            demo(r#"{"t":"demo.fill","slot":"media"}"#),
            Ok(DemoIn::Fill {
                slot: HomeSlot::Media,
                on: true
            })
        );
        assert_eq!(
            demo(r#"{"t":"demo.fill","slot":"week","on":false}"#),
            Ok(DemoIn::Fill {
                slot: HomeSlot::Week,
                on: false
            })
        );
    }

    #[test]
    fn rejects_bad_demo_messages() {
        assert!(matches!(
            demo(r#"{"t":"demo.show","view":"nope"}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            demo(r#"{"t":"demo.fill","slot":"nope"}"#),
            Err(ProtocolError::Semantic(_))
        ));
        assert!(matches!(
            demo(r#"{"t":"demo.activity"}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert!(matches!(
            demo(r#"{"t":"demo.activity","on":true,"ms":-1}"#),
            Err(ProtocolError::Invalid(_))
        ));
        assert_eq!(
            demo(r#"{"t":"demo.x"}"#),
            Err(ProtocolError::unknown_message("demo", "x"))
        );
    }
}
