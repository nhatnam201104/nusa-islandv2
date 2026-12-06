//! Định tuyến theo tiền tố `<feature>.<tên>` (nền chung T1, Q1).
//! Test của Mốc 1 nằm nguyên ở `tests.rs`, không sửa.

use super::*;

fn parse_err(line: &str) -> ProtocolError {
    match parse_line(line) {
        Ok(msg) => panic!("expected error for {line:?}, got {msg:?}"),
        Err(e) => e,
    }
}

#[test]
fn known_feature_with_unknown_message_names_the_feature() {
    for feature in [
        "media",
        "system",
        "clipboard",
        "calendar",
        "tray",
        "notifications",
    ] {
        let err = parse_err(&format!(r#"{{"t":"{feature}.x"}}"#));
        assert_eq!(
            err,
            ProtocolError::UnknownMessage {
                feature: feature.to_owned(),
                name: "x".to_owned(),
            }
        );
        let text = err.to_string();
        assert!(text.contains(&format!("`{feature}`")), "{text}");
        assert!(text.contains(&format!("{feature}.x")), "{text}");
    }
}

#[test]
fn feature_name_may_contain_dots_and_is_passed_whole() {
    assert_eq!(
        parse_err(r#"{"t":"media.a.b"}"#),
        ProtocolError::UnknownMessage {
            feature: "media".to_owned(),
            name: "a.b".to_owned(),
        }
    );
}

#[test]
fn unknown_prefix_is_rejected_and_named() {
    let err = parse_err(r#"{"t":"abc.x"}"#);
    assert!(matches!(err, ProtocolError::Invalid(_)), "{err:?}");
    assert!(err.to_string().contains("abc"), "{err}");
}

#[test]
fn core_names_are_not_feature_prefixes() {
    // `open.x` không phải tin `open` của core, cũng không phải feature nào.
    assert!(matches!(
        parse_err(r#"{"t":"open.x","reason":"click"}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn rejects_empty_or_dot_only_tags() {
    for t in ["", ".", "..", "media.", ".x"] {
        let line = format!(r#"{{"t":"{t}"}}"#);
        assert!(
            matches!(parse_err(&line), ProtocolError::Invalid(_)),
            "{line}"
        );
    }
}

#[test]
fn rejects_non_string_tag() {
    assert!(matches!(parse_err(r#"{"t":1}"#), ProtocolError::Invalid(_)));
    assert!(matches!(
        parse_err(r#"{"t":null}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn feature_prefix_is_case_sensitive() {
    assert!(matches!(
        parse_err(r#"{"t":"Media.x"}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn every_error_kind_has_readable_text() {
    let too_long = ProtocolError::TooLong { len: 70_000 }.to_string();
    assert!(too_long.contains("70000"), "{too_long}");
    let semantic = parse_err(r#"{"t":"dock","w":0,"h":32}"#).to_string();
    assert!(semantic.contains("non-zero"), "{semantic}");
    let unknown = ProtocolError::unknown_message("media", "x").to_string();
    assert!(unknown.contains("media.x"), "{unknown}");
}

#[test]
fn glass_rect_decodes_from_wire_array() {
    let back: Outbound =
        serde_json::from_str(r#"{"t":"glass","rect":[1.0,2.0,3.0,4.0,5.0]}"#).unwrap();
    assert_eq!(
        back,
        Outbound::Glass {
            rect: Some(GlassRect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
                r: 5.0
            })
        }
    );
}

#[test]
fn reveal_accepts_activity_reason() {
    assert_eq!(
        parse_line(r#"{"t":"reveal","on":true,"reason":"activity"}"#).unwrap(),
        Inbound::Reveal {
            on: true,
            reason: RevealReason::Activity
        }
    );
}

#[test]
fn parses_step_tab_directions_and_rejects_invalid() {
    assert_eq!(
        parse_line(r#"{"t":"step_tab","dir":"prev"}"#).unwrap(),
        Inbound::StepTab {
            dir: crate::tabs::TabStep::Prev
        }
    );
    assert_eq!(
        parse_line(r#"{"t":"step_tab","dir":"next"}"#).unwrap(),
        Inbound::StepTab {
            dir: crate::tabs::TabStep::Next
        }
    );
    assert!(matches!(
        parse_line(r#"{"t":"step_tab","dir":"up"}"#).unwrap_err(),
        ProtocolError::Invalid(_)
    ));
}
