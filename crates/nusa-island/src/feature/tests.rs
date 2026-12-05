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
    // Chỉ kiểm tra các feature placeholder chưa triển khai (Clipboard); Media và System do M2/M3 đảm nhiệm.
    let mut checked = false;
    for f in registry() {
        if f.id() == FeatureId::Clipboard {
            assert_eq!(f.contributions(), Contributions::default(), "{:?}", f.id());
            checked = true;
        }
    }
    assert!(checked, "Clipboard phải có mặt trong registry()");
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
    // Chỉ chạy kiểm tra panic trên port đối với feature placeholder chưa triển khai (Clipboard).
    let mut checked = false;
    for f in registry() {
        if f.id() == FeatureId::Clipboard {
            f.start(ports.clone());
            f.on_message(&FeatureIn::Test { to: f.id(), n: 0 });
            f.set_visible(false);
            f.set_active(ViewTarget::Collapsed, true);
            f.set_active(ViewTarget::HomeSlot(HomeSlot::Media), false);
            f.set_active(ViewTarget::View(View::Home), false);
            checked = true;
        }
    }
    assert!(checked, "Clipboard phải có mặt trong registry()");
}

#[test]
fn host_registers_all_features_without_conflicts_or_panics() {
    use std::cell::RefCell;

    use super::host::{Host, HostPorts};
    use crate::protocol::LogLevel;

    // Thu thập mọi log lỗi khi dựng Host từ registry() để đảm bảo không trùng id hoặc đè màn/ô home.
    let errors: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let log_errors = Rc::clone(&errors);
    let ports = HostPorts {
        send: Rc::new(|_| {}),
        log: Rc::new(move |level, msg| {
            if level == LogLevel::Error {
                log_errors.borrow_mut().push(msg);
            }
        }),
        activity: Rc::new(|_, _| {}),
        select: Rc::new(|_| {}),
    };

    let features = registry();
    let expected: Vec<_> = features
        .iter()
        .map(|f| (f.id(), f.contributions()))
        .collect();
    let host = Host::new(features, ports);

    assert!(
        errors.borrow().is_empty(),
        "Host::new không được ghi log lỗi khi đăng ký registry(): {:?}",
        errors.borrow()
    );
    // Đảm bảo từng màn và ô home của mỗi feature đều thuộc đúng chủ sở hữu.
    for (id, contrib) in expected {
        for view in contrib.views {
            assert_eq!(host.owner_of_view(view), Some(id));
        }
        for slot in contrib.home_slots {
            assert_eq!(host.owner_of_slot(slot), Some(id));
        }
    }
}
