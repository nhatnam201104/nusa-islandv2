//! Tin `demo.*` (nền chung Q5, T9): chỉ bản debug, chỉ khi `NUSA_DEMO=1`.

use serde::Deserialize;

use super::PREFIX;
use crate::metrics::View;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum DemoIn {
    /// `demo.activity {on, ms?}`: có `ms` thì là loại ngắn, không có thì loại dài.
    Activity { on: bool, ms: Option<u32> },
    /// `demo.show {view}`: xin đổi màn qua `Ports::select`.
    Show { view: View },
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
            demo(r#"{"t":"demo.show","view":"calendar"}"#),
            Ok(DemoIn::Show {
                view: View::Calendar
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
