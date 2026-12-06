use super::*;

fn parse_ok(line: &str) -> Inbound {
    parse_line(line).unwrap_or_else(|e| panic!("parse {line:?} failed: {e}"))
}

fn parse_err(line: &str) -> ProtocolError {
    match parse_line(line) {
        Ok(msg) => panic!("expected error for {line:?}, got {msg:?}"),
        Err(e) => e,
    }
}

// ---------- Extension → Rust ----------

#[test]
fn parses_hello_with_monitor() {
    let msg = parse_ok(r#"{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":1.0}}"#);
    assert_eq!(
        msg,
        Inbound::Hello {
            proto: 1,
            monitor: Monitor {
                w: 1920,
                h: 1080,
                scale: 1.0
            },
        }
    );
}

#[test]
fn parses_open_close_toggle_with_reason() {
    assert_eq!(
        parse_ok(r#"{"t":"open","reason":"click"}"#),
        Inbound::Open {
            reason: OpenReason::Click
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"close","reason":"hover"}"#),
        Inbound::Close {
            reason: OpenReason::Hover
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"toggle","reason":"key"}"#),
        Inbound::Toggle {
            reason: OpenReason::Key
        }
    );
}

#[test]
fn parses_dock_with_size_and_undock() {
    assert_eq!(
        parse_ok(r#"{"t":"dock","w":300,"h":32}"#),
        Inbound::Dock(Some(DockSize { w: 300, h: 32 }))
    );
    assert_eq!(
        parse_ok(r#"{"t":"dock","w":null,"h":null}"#),
        Inbound::Dock(None)
    );
    assert_eq!(parse_ok(r#"{"t":"dock"}"#), Inbound::Dock(None));
}

#[test]
fn parses_visible_and_reveal() {
    assert_eq!(
        parse_ok(r#"{"t":"visible","on":false}"#),
        Inbound::Visible { on: false }
    );
    assert_eq!(
        parse_ok(r#"{"t":"reveal","on":true,"reason":"hover"}"#),
        Inbound::Reveal {
            on: true,
            reason: RevealReason::Hover
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"reveal","on":true,"reason":"edge"}"#),
        Inbound::Reveal {
            on: true,
            reason: RevealReason::Edge
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"reveal","on":false,"reason":"panel"}"#),
        Inbound::Reveal {
            on: false,
            reason: RevealReason::Panel
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"home_slots","slots":["media","unknown","meters","media"]}"#),
        Inbound::HomeSlots {
            slots: vec![HomeSlot::Media, HomeSlot::Meters]
        }
    );
    assert_eq!(
        parse_ok(r#"{"t":"home_slots","slots":[]}"#),
        Inbound::HomeSlots { slots: Vec::new() }
    );
}

#[test]
fn ignores_unknown_fields_for_forward_compat() {
    assert_eq!(
        parse_ok(r#"{"t":"visible","on":true,"extra":42}"#),
        Inbound::Visible { on: true }
    );
}

#[test]
fn tolerates_surrounding_whitespace_and_crlf() {
    assert_eq!(
        parse_ok("  {\"t\":\"visible\",\"on\":true}\r\n"),
        Inbound::Visible { on: true }
    );
}

#[test]
fn rejects_unknown_type() {
    assert!(matches!(
        parse_err(r#"{"t":"explode"}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn rejects_missing_tag() {
    assert!(matches!(
        parse_err(r#"{"on":true}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn rejects_missing_required_field() {
    assert!(matches!(
        parse_err(r#"{"t":"visible"}"#),
        ProtocolError::Invalid(_)
    ));
    assert!(matches!(
        parse_err(r#"{"t":"open"}"#),
        ProtocolError::Invalid(_)
    ));
    assert!(matches!(
        parse_err(r#"{"t":"hello","proto":1}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn rejects_wrong_field_type_and_unknown_enum_value() {
    assert!(matches!(
        parse_err(r#"{"t":"visible","on":"yes"}"#),
        ProtocolError::Invalid(_)
    ));
    assert!(matches!(
        parse_err(r#"{"t":"open","reason":"telepathy"}"#),
        ProtocolError::Invalid(_)
    ));
}

#[test]
fn rejects_malformed_json_and_non_object() {
    assert!(matches!(parse_err("{\"t\":"), ProtocolError::Invalid(_)));
    assert!(matches!(parse_err("[1,2]"), ProtocolError::Invalid(_)));
    assert!(matches!(parse_err("open click"), ProtocolError::Invalid(_)));
}

#[test]
fn rejects_empty_line() {
    assert_eq!(parse_err(""), ProtocolError::Empty);
    assert_eq!(parse_err("   \n"), ProtocolError::Empty);
}

#[test]
fn rejects_oversized_line() {
    let pad = "x".repeat(MAX_LINE_BYTES);
    let line = format!(r#"{{"t":"visible","on":true,"pad":"{pad}"}}"#);
    assert!(matches!(parse_err(&line), ProtocolError::TooLong { .. }));
}

#[test]
fn rejects_half_specified_dock() {
    assert!(matches!(
        parse_err(r#"{"t":"dock","w":300}"#),
        ProtocolError::Semantic(_)
    ));
    assert!(matches!(
        parse_err(r#"{"t":"dock","w":null,"h":32}"#),
        ProtocolError::Semantic(_)
    ));
}

#[test]
fn rejects_zero_dock_size() {
    assert!(matches!(
        parse_err(r#"{"t":"dock","w":0,"h":32}"#),
        ProtocolError::Semantic(_)
    ));
}

#[test]
fn rejects_degenerate_monitor() {
    let bad = [
        r#"{"t":"hello","proto":1,"monitor":{"w":0,"h":1080,"scale":1.0}}"#,
        r#"{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":0.0}}"#,
        r#"{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":-1.0}}"#,
    ];
    for line in bad {
        assert!(
            matches!(parse_err(line), ProtocolError::Semantic(_)),
            "{line}"
        );
    }
}

#[test]
fn error_messages_are_human_readable() {
    assert!(parse_err("").to_string().contains("empty"));
    assert!(
        parse_err(r#"{"t":"explode"}"#)
            .to_string()
            .contains("explode")
    );
}

// ---------- Rust → extension ----------

fn decode(line: &str) -> serde_json::Value {
    assert!(line.ends_with('\n'), "line must end with newline: {line:?}");
    assert_eq!(
        line.matches('\n').count(),
        1,
        "exactly one newline: {line:?}"
    );
    serde_json::from_str(line.trim_end()).expect("valid JSON")
}

#[test]
fn encodes_ready() {
    let v = decode(&encode_line(&Outbound::Ready {
        proto: PROTO_VERSION,
        version: "0.1.0".into(),
    }));
    assert_eq!(
        v,
        serde_json::json!({"t":"ready","proto":1,"version":"0.1.0"})
    );
}

#[test]
fn encodes_state_and_activity() {
    let v = decode(&encode_line(&Outbound::State {
        expanded: true,
        view: "home".into(),
    }));
    assert_eq!(
        v,
        serde_json::json!({"t":"state","expanded":true,"view":"home"})
    );
    let v = decode(&encode_line(&Outbound::Activity {
        on: false,
        kind: None,
    }));
    assert_eq!(v, serde_json::json!({"t":"activity","on":false}));
    let v = decode(&encode_line(&Outbound::Activity {
        on: true,
        kind: Some(ActivityKindWire::Long),
    }));
    assert_eq!(
        v,
        serde_json::json!({"t":"activity","on":true,"kind":"long"})
    );
    let v = decode(&encode_line(&Outbound::Activity {
        on: true,
        kind: Some(ActivityKindWire::Short),
    }));
    assert_eq!(
        v,
        serde_json::json!({"t":"activity","on":true,"kind":"short"})
    );
    let v = decode(&encode_line(&Outbound::Hover { on: true }));
    assert_eq!(v, serde_json::json!({"t":"hover","on":true}));
}

#[test]
fn encodes_glass_rect_and_explicit_null() {
    let rect = GlassRect {
        x: 10.0,
        y: 0.0,
        w: 400.0,
        h: 24.0,
        r: 12.0,
    };
    let v = decode(&encode_line(&Outbound::Glass { rect: Some(rect) }));
    assert_eq!(
        v,
        serde_json::json!({"t":"glass","rect":[10.0,0.0,400.0,24.0,12.0]})
    );
    let v = decode(&encode_line(&Outbound::Glass { rect: None }));
    assert_eq!(v, serde_json::json!({"t":"glass","rect":null}));
}

#[test]
fn encodes_log_and_escapes_newlines_in_message() {
    let line = encode_line(&Outbound::Log {
        level: LogLevel::Warn,
        msg: "a\nb".into(),
    });
    let v = decode(&line);
    assert_eq!(
        v,
        serde_json::json!({"t":"log","level":"warn","msg":"a\nb"})
    );
}

#[test]
fn outbound_roundtrips_through_serde() {
    let msgs = [
        Outbound::Ready {
            proto: 1,
            version: "x".into(),
        },
        Outbound::State {
            expanded: false,
            view: "collapsed".into(),
        },
        Outbound::Activity {
            on: false,
            kind: None,
        },
        Outbound::Activity {
            on: true,
            kind: Some(ActivityKindWire::Long),
        },
        Outbound::Activity {
            on: true,
            kind: Some(ActivityKindWire::Short),
        },
        Outbound::Glass { rect: None },
        Outbound::HomeSlots {
            slots: vec!["media".into(), "meters".into()],
        },
        Outbound::Log {
            level: LogLevel::Error,
            msg: "boom".into(),
        },
    ];
    for m in msgs {
        let back: Outbound = serde_json::from_str(encode_line(&m).trim_end()).unwrap();
        assert_eq!(back, m);
    }
    let compat: Outbound = serde_json::from_str(r#"{"t":"activity","on":true}"#).unwrap();
    assert_eq!(
        compat,
        Outbound::Activity {
            on: true,
            kind: None
        }
    );
}
