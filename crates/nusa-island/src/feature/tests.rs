use super::*;
use crate::protocol::{Inbound, encode_feature_line, parse_line};

#[test]
fn registry_has_every_feature_once_in_decision_2_order() {
    let ids: Vec<_> = registry().iter().map(|f| f.id()).collect();
    assert_eq!(
        ids,
        [
            FeatureId::Media,
            FeatureId::System,
            FeatureId::Clipboard,
            FeatureId::Calendar,
            FeatureId::Tray,
            FeatureId::Notifications,
        ]
    );
}

#[test]
fn every_registered_feature_survives_headless_worker_lifecycle() {
    let ports = Ports {
        send: Rc::new(|_| {}),
        log: Rc::new(|_, _| {}),
        activity: Rc::new(|_| {}),
        select: Rc::new(|_| {}),
    };
    let features = registry();
    assert!(
        features.iter().any(|f| f.id() == FeatureId::Clipboard),
        "Clipboard phải có mặt trong registry()"
    );
    for f in features {
        let _ = f.contributions();
        f.start(ports.clone());
        f.on_message(&FeatureIn::Test { to: f.id(), n: 0 });
        f.set_visible(false);
        f.set_active(ViewTarget::Collapsed, true);
        f.set_active(ViewTarget::HomeSlot(HomeSlot::Media), false);
        f.set_active(ViewTarget::View(View::Home), false);
    }
}

#[test]
fn id_names_match_message_prefixes() {
    assert_eq!(FeatureId::Media.as_str(), "media");
    assert_eq!(FeatureId::System.as_str(), "system");
    assert_eq!(FeatureId::Clipboard.as_str(), "clipboard");
    assert_eq!(FeatureId::Calendar.as_str(), "calendar");
    assert_eq!(FeatureId::Tray.as_str(), "tray");
    assert_eq!(FeatureId::Notifications.as_str(), "notifications");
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

// Kiểm tra Host lắp ráp mọi feature từ registry().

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
