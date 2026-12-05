use super::*;
use crate::protocol::{Inbound, encode_feature_line, parse_line};

#[test]
fn registry_has_every_feature_once_in_decision_2_order() {
    let ids: Vec<_> = registry().iter().map(|f| f.id()).collect();
    assert_eq!(
        ids,
        [FeatureId::Media, FeatureId::System, FeatureId::Clipboard]
    );
}

#[test]
fn placeholder_features_contribute_nothing_yet() {
    for f in registry() {
        assert_eq!(f.contributions(), Contributions::default(), "{:?}", f.id());
    }
}

#[test]
fn id_names_match_message_prefixes() {
    assert_eq!(FeatureId::Media.as_str(), "media");
    assert_eq!(FeatureId::System.as_str(), "system");
    assert_eq!(FeatureId::Clipboard.as_str(), "clipboard");
}

#[test]
fn inbound_and_outbound_report_their_feature() {
    let msg = FeatureIn::Test {
        to: FeatureId::System,
        n: 1,
    };
    assert_eq!(msg.id(), FeatureId::System);
    let out = FeatureOut::Test {
        from: FeatureId::Clipboard,
        n: 1,
    };
    assert_eq!(out.id(), FeatureId::Clipboard);
}

#[test]
fn feature_outbound_is_written_without_a_wrapper() {
    let line = encode_feature_line(&FeatureOut::Test {
        from: FeatureId::Media,
        n: 3,
    });
    assert!(
        line.ends_with('\n') && line.matches('\n').count() == 1,
        "{line:?}"
    );
    let v: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(v, serde_json::json!({"from":"media","n":3}));
}

#[test]
fn core_messages_are_never_feature_messages() {
    let msg = parse_line(r#"{"t":"visible","on":true}"#).unwrap();
    assert!(!matches!(msg, Inbound::Feature(_)));
}

#[test]
fn placeholder_features_accept_every_lifecycle_call() {
    let ports = Ports {
        send: Rc::new(|_| panic!("placeholder must not send")),
        log: Rc::new(|_, _| panic!("placeholder must not log")),
        activity: Rc::new(|_| panic!("placeholder must not report activity")),
        select: Rc::new(|_| panic!("placeholder must not select")),
    };
    for f in registry() {
        f.start(ports.clone());
        f.on_message(&FeatureIn::Test { to: f.id(), n: 0 });
        f.set_visible(false);
        f.set_active(ViewTarget::Collapsed, true);
        f.set_active(ViewTarget::HomeSlot(HomeSlot::Media), false);
        f.set_active(ViewTarget::View(View::Home), false);
    }
}
