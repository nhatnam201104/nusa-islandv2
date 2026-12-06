use std::cell::RefCell;

use super::*;
use crate::feature::ActivityKind;

/// Feature giả: ghi lại mọi lần được gọi, panic khi được gọi `panic_on`.
struct Fake {
    id: FeatureId,
    calls: RefCell<Vec<String>>,
    ports: RefCell<Option<Ports>>,
    panic_on: Option<&'static str>,
    contributions: Contributions,
    collapsed_width: Option<f64>,
}

impl Fake {
    fn new(id: FeatureId) -> Rc<Self> {
        Self::build(id, None, Contributions::default())
    }

    fn panicking(id: FeatureId, on: &'static str) -> Rc<Self> {
        Self::build(id, Some(on), Contributions::default())
    }

    fn with(id: FeatureId, contributions: Contributions) -> Rc<Self> {
        Self::build(id, None, contributions)
    }

    fn build(
        id: FeatureId,
        panic_on: Option<&'static str>,
        contributions: Contributions,
    ) -> Rc<Self> {
        Self::build_wide(id, panic_on, contributions, None)
    }

    fn build_wide(
        id: FeatureId,
        panic_on: Option<&'static str>,
        contributions: Contributions,
        collapsed_width: Option<f64>,
    ) -> Rc<Self> {
        Rc::new(Self {
            id,
            calls: RefCell::new(Vec::new()),
            ports: RefCell::new(None),
            panic_on,
            contributions,
            collapsed_width,
        })
    }

    fn record(&self, call: String) {
        let name = call.split('(').next().unwrap_or_default().to_owned();
        self.calls.borrow_mut().push(call);
        if self.panic_on == Some(name.as_str()) {
            panic!("fake {} panics in {name}", self.id.as_str());
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    fn ports(&self) -> Ports {
        self.ports.borrow().clone().expect("started")
    }
}

impl Feature for Fake {
    fn id(&self) -> FeatureId {
        self.id
    }

    fn start(&self, ports: Ports) {
        self.ports.replace(Some(ports));
        self.record("start".into());
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Test { n, .. } = msg else {
            panic!("fake only gets test messages");
        };
        self.record(format!("on_message({n})"));
    }

    fn set_visible(&self, on: bool) {
        self.record(format!("set_visible({on})"));
    }

    fn set_active(&self, target: ViewTarget, on: bool) {
        self.record(format!("set_active({target:?},{on})"));
    }

    fn contributions(&self) -> Contributions {
        self.contributions.clone()
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        self.record(format!("build_view({view:?})"));
        None
    }

    fn build_home_slot(&self, slot: HomeSlot) -> Option<gtk::Widget> {
        self.record(format!("build_home_slot({slot:?})"));
        None
    }

    fn build_collapsed(&self) -> Option<crate::feature::CollapsedParts> {
        self.record("build_collapsed".into());
        None
    }

    fn collapsed_width(&self) -> Option<f64> {
        self.collapsed_width
    }

    fn build_collapsed_bar(&self) -> Option<gtk::Widget> {
        self.record("build_collapsed_bar".into());
        None
    }
}

/// Ghi lại mọi thứ host đẩy ra Controller.
#[derive(Default)]
struct Recorder {
    sent: RefCell<Vec<FeatureOut>>,
    logs: RefCell<Vec<(LogLevel, String)>>,
    activity: RefCell<Vec<(FeatureId, ActivityUpdate)>>,
    selected: RefCell<Vec<View>>,
}

impl Recorder {
    fn errors(&self) -> Vec<String> {
        self.logs
            .borrow()
            .iter()
            .filter(|(level, _)| *level == LogLevel::Error)
            .map(|(_, msg)| msg.clone())
            .collect()
    }
}

fn host(features: &[Rc<Fake>]) -> (Host, Rc<Recorder>) {
    let rec = Rc::new(Recorder::default());
    let (send, log, activity, select) = (rec.clone(), rec.clone(), rec.clone(), rec.clone());
    let ports = HostPorts {
        send: Rc::new(move |m| send.sent.borrow_mut().push(m)),
        log: Rc::new(move |l, m| log.logs.borrow_mut().push((l, m))),
        activity: Rc::new(move |id, u| activity.activity.borrow_mut().push((id, u))),
        select: Rc::new(move |v| select.selected.borrow_mut().push(v)),
    };
    let features = features
        .iter()
        .map(|f| Rc::clone(f) as Rc<dyn Feature>)
        .collect();
    (Host::new(features, ports), rec)
}

fn msg(to: FeatureId, n: u32) -> FeatureIn {
    FeatureIn::Test { to, n }
}

#[test]
fn message_reaches_only_the_feature_with_that_id() {
    let (media, system) = (Fake::new(FeatureId::Media), Fake::new(FeatureId::System));
    let (host, _) = host(&[media.clone(), system.clone()]);
    host.dispatch(&msg(FeatureId::System, 7));
    assert!(media.calls().is_empty());
    assert_eq!(system.calls(), ["on_message(7)"]);
}

#[test]
fn message_for_missing_feature_is_logged_and_dropped() {
    let media = Fake::new(FeatureId::Media);
    let (host, rec) = host(std::slice::from_ref(&media));
    host.dispatch(&msg(FeatureId::Clipboard, 1));
    assert!(media.calls().is_empty());
    let logs = rec.logs.borrow();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].0, LogLevel::Warn);
    assert!(logs[0].1.contains("clipboard"), "{}", logs[0].1);
}

#[test]
fn visibility_reaches_every_feature_in_registration_order() {
    let fakes = [
        Fake::new(FeatureId::Media),
        Fake::new(FeatureId::System),
        Fake::new(FeatureId::Clipboard),
    ];
    let (host, _) = host(&fakes);
    host.set_visible(false);
    host.set_visible(true);
    for f in &fakes {
        assert_eq!(f.calls(), ["set_visible(false)", "set_visible(true)"]);
    }
}

#[test]
fn start_runs_once_even_after_a_second_hello() {
    let media = Fake::new(FeatureId::Media);
    let (host, _) = host(std::slice::from_ref(&media));
    host.start();
    host.start();
    assert_eq!(media.calls(), ["start"]);
}

#[test]
fn panicking_feature_is_disabled_and_others_keep_working() {
    let media = Fake::panicking(FeatureId::Media, "on_message");
    let system = Fake::new(FeatureId::System);
    let (host, rec) = host(&[media.clone(), system.clone()]);

    host.dispatch(&msg(FeatureId::Media, 1));
    host.dispatch(&msg(FeatureId::System, 2));
    host.set_visible(false);
    host.dispatch(&msg(FeatureId::Media, 3));

    assert_eq!(media.calls(), ["on_message(1)"], "no calls after the panic");
    assert_eq!(system.calls(), ["on_message(2)", "set_visible(false)"]);
    assert!(!host.is_running(FeatureId::Media));
    assert!(host.is_running(FeatureId::System));
    let errors = rec.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("media") && errors[0].contains("on_message"),
        "{}",
        errors[0]
    );
}

#[test]
fn panic_in_start_does_not_stop_later_features_from_starting() {
    let media = Fake::panicking(FeatureId::Media, "start");
    let system = Fake::new(FeatureId::System);
    let (host, _) = host(&[media.clone(), system.clone()]);
    host.start();
    assert_eq!(system.calls(), ["start"]);
    assert!(!host.is_running(FeatureId::Media));
}

#[test]
fn ports_tag_log_and_activity_with_the_feature_id() {
    let media = Fake::new(FeatureId::Media);
    let (host, rec) = host(std::slice::from_ref(&media));
    host.start();
    let ports = media.ports();
    (ports.log)(LogLevel::Info, "hello".into());
    let update = ActivityUpdate {
        on: true,
        kind: ActivityKind::Long,
    };
    (ports.activity)(update);
    (ports.select)(View::Music);

    assert_eq!(
        *rec.logs.borrow(),
        [(LogLevel::Info, "media: hello".to_owned())]
    );
    assert_eq!(*rec.activity.borrow(), [(FeatureId::Media, update)]);
    assert_eq!(*rec.selected.borrow(), [View::Music]);
}

#[test]
fn feature_can_send_only_its_own_messages() {
    let media = Fake::new(FeatureId::Media);
    let (host, rec) = host(std::slice::from_ref(&media));
    host.start();
    let ports = media.ports();
    (ports.send)(FeatureOut::Test {
        from: FeatureId::Media,
        n: 1,
    });
    (ports.send)(FeatureOut::Test {
        from: FeatureId::System,
        n: 2,
    });
    assert_eq!(
        *rec.sent.borrow(),
        [FeatureOut::Test {
            from: FeatureId::Media,
            n: 1
        }]
    );
    let errors = rec.errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("system"), "{}", errors[0]);
}

#[test]
fn ports_of_a_failed_feature_go_quiet() {
    let media = Fake::panicking(FeatureId::Media, "set_visible");
    let (host, rec) = host(std::slice::from_ref(&media));
    host.start();
    let ports = media.ports();
    host.set_visible(false);
    let before = rec.logs.borrow().len();

    (ports.send)(FeatureOut::Test {
        from: FeatureId::Media,
        n: 1,
    });
    (ports.log)(LogLevel::Info, "late".into());
    (ports.activity)(ActivityUpdate {
        on: true,
        kind: ActivityKind::Short { ms: 1500 },
    });
    (ports.select)(View::Music);

    assert!(rec.sent.borrow().is_empty());
    assert_eq!(rec.logs.borrow().len(), before);
    assert!(rec.activity.borrow().is_empty());
    assert!(rec.selected.borrow().is_empty());
}

#[test]
fn set_active_reaches_only_the_owner() {
    let (media, system) = (Fake::new(FeatureId::Media), Fake::new(FeatureId::System));
    let (host, _) = host(&[media.clone(), system.clone()]);
    host.set_active(FeatureId::Media, ViewTarget::View(View::Music), true);
    assert_eq!(media.calls(), ["set_active(View(Music),true)"]);
    assert!(system.calls().is_empty());
}

#[test]
fn owners_come_from_contributions() {
    let media = Fake::with(
        FeatureId::Media,
        Contributions {
            views: vec![View::Music, View::MusicOutput],
            home_slots: vec![HomeSlot::Media],
            collapsed: true,
        },
    );
    let system = Fake::with(
        FeatureId::System,
        Contributions {
            home_slots: vec![HomeSlot::Mixer, HomeSlot::Meters],
            ..Contributions::default()
        },
    );
    let (host, rec) = host(&[media, system]);
    assert_eq!(
        host.owner_of_view(View::MusicOutput),
        Some(FeatureId::Media)
    );
    assert_eq!(host.owner_of_view(View::Calendar), None);
    assert_eq!(
        host.owner_of_slot(HomeSlot::Meters),
        Some(FeatureId::System)
    );
    assert_eq!(host.owner_of_slot(HomeSlot::Week), None);
    let owned = host.owned_views();
    assert_eq!(owned.len(), 2);
    assert!(owned.contains(&View::Music) && owned.contains(&View::MusicOutput));
    let ids: Vec<_> = host.contributions().map(|(id, _)| id).collect();
    assert_eq!(ids, [FeatureId::Media, FeatureId::System]);
    assert!(rec.logs.borrow().is_empty());
}

#[test]
fn conflicting_claims_keep_the_first_owner_and_log() {
    let media = Fake::with(
        FeatureId::Media,
        Contributions {
            views: vec![View::Music],
            ..Contributions::default()
        },
    );
    let system = Fake::with(
        FeatureId::System,
        Contributions {
            views: vec![View::Music],
            ..Contributions::default()
        },
    );
    let (host, rec) = host(&[media, system]);
    assert_eq!(host.owner_of_view(View::Music), Some(FeatureId::Media));
    let errors = rec.errors();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].contains("Music") && errors[0].contains("system"),
        "{}",
        errors[0]
    );
}

#[test]
fn duplicate_feature_id_keeps_the_first() {
    let (first, second) = (Fake::new(FeatureId::Media), Fake::new(FeatureId::Media));
    let (host, rec) = host(&[first.clone(), second.clone()]);
    host.dispatch(&msg(FeatureId::Media, 5));
    assert_eq!(first.calls(), ["on_message(5)"]);
    assert!(second.calls().is_empty());
    assert_eq!(rec.errors().len(), 1);
}

fn media_with_music_and_collapsed(panic_on: Option<&'static str>) -> Rc<Fake> {
    Fake::build(
        FeatureId::Media,
        panic_on,
        Contributions {
            views: vec![View::Music],
            collapsed: true,
            ..Contributions::default()
        },
    )
}

#[test]
fn build_view_asks_only_the_owner() {
    let media = media_with_music_and_collapsed(None);
    let system = Fake::new(FeatureId::System);
    let (host, _) = host(&[media.clone(), system.clone()]);
    assert!(host.build_view(View::Music).is_none());
    assert!(host.build_view(View::Calendar).is_none(), "no owner");
    assert_eq!(media.calls(), ["build_view(Music)"]);
    assert!(system.calls().is_empty());
}

#[test]
fn collapsed_content_is_built_only_for_features_that_offer_it() {
    let media = media_with_music_and_collapsed(None);
    let system = Fake::new(FeatureId::System);
    let (host, _) = host(&[media.clone(), system.clone()]);
    assert!(host.has_collapsed(FeatureId::Media));
    assert!(!host.has_collapsed(FeatureId::System));
    assert!(!host.has_collapsed(FeatureId::Clipboard), "not registered");
    host.build_collapsed(FeatureId::Media);
    host.build_collapsed(FeatureId::System);
    assert_eq!(media.calls(), ["build_collapsed"]);
    assert!(system.calls().is_empty());
}

#[test]
fn panic_while_building_disables_the_feature() {
    let media = media_with_music_and_collapsed(Some("build_view"));
    let (host, rec) = host(std::slice::from_ref(&media));
    assert!(host.build_view(View::Music).is_none());
    assert!(!host.is_running(FeatureId::Media));
    assert!(
        !host.has_collapsed(FeatureId::Media),
        "a failed feature shows nothing"
    );
    assert!(host.build_collapsed(FeatureId::Media).is_none());
    assert_eq!(media.calls(), ["build_view(Music)"]);
    assert_eq!(rec.errors().len(), 1);
}

#[test]
fn build_home_slot_and_set_home_active_reach_each_slot_owner() {
    let media = Fake::with(
        FeatureId::Media,
        Contributions {
            home_slots: vec![HomeSlot::Media],
            ..Contributions::default()
        },
    );
    let system = Fake::with(
        FeatureId::System,
        Contributions {
            home_slots: vec![HomeSlot::Mixer, HomeSlot::Meters],
            ..Contributions::default()
        },
    );
    let (host, _) = host(&[media.clone(), system.clone()]);
    assert!(host.build_home_slot(HomeSlot::Media).is_none());
    assert!(host.build_home_slot(HomeSlot::Week).is_none());
    host.set_home_active(true);
    assert_eq!(
        media.calls(),
        ["build_home_slot(Media)", "set_active(HomeSlot(Media),true)"]
    );
    assert_eq!(
        system.calls(),
        [
            "set_active(HomeSlot(Mixer),true)",
            "set_active(HomeSlot(Meters),true)"
        ]
    );
    assert_eq!(
        host.owned_home_slots(),
        vec![HomeSlot::Media, HomeSlot::Mixer, HomeSlot::Meters]
    );
    // Ẩn ô Meters khi Home vẫn mở: chỉ Meters nhận set_active(false), các ô khác không gọi lặp.
    host.sync_home_active(true, &[HomeSlot::Media, HomeSlot::Mixer]);
    assert_eq!(media.calls().len(), 2);
    assert_eq!(
        system.calls(),
        [
            "set_active(HomeSlot(Mixer),true)",
            "set_active(HomeSlot(Meters),true)",
            "set_active(HomeSlot(Meters),false)",
        ]
    );
}

#[test]
fn wide_collapsed_width_and_bar_builder_respect_contributions_and_panics() {
    let media = Fake::build_wide(
        FeatureId::Media,
        None,
        Contributions {
            collapsed: false,
            ..Contributions::default()
        },
        Some(340.0),
    );
    let system = Fake::build_wide(
        FeatureId::System,
        None,
        Contributions {
            collapsed: true,
            ..Contributions::default()
        },
        Some(crate::metrics::OSD_COLLAPSED_WIDTH),
    );
    let clipboard = Fake::build_wide(
        FeatureId::Clipboard,
        Some("build_collapsed_bar"),
        Contributions {
            collapsed: true,
            ..Contributions::default()
        },
        Some(999.0),
    );
    let (host, rec) = host(&[media.clone(), system.clone(), clipboard.clone()]);
    assert_eq!(
        host.collapsed_width(FeatureId::Media),
        None,
        "collapsed=false ignores custom width"
    );
    assert_eq!(
        host.collapsed_width(FeatureId::System),
        Some(crate::metrics::OSD_COLLAPSED_WIDTH)
    );
    assert_eq!(
        host.collapsed_width(FeatureId::Clipboard),
        Some(crate::metrics::MAX_COLLAPSED_WIDTH)
    );
    let widths = host.collapsed_widths();
    assert_eq!(
        widths[FeatureId::System.index()],
        Some(crate::metrics::OSD_COLLAPSED_WIDTH)
    );
    assert!(host.build_collapsed_bar(FeatureId::Media).is_none());
    assert!(host.build_collapsed_bar(FeatureId::System).is_none());
    assert!(media.calls().is_empty());
    assert_eq!(system.calls(), ["build_collapsed_bar"]);

    assert!(host.build_collapsed_bar(FeatureId::Clipboard).is_none());
    assert!(!host.is_running(FeatureId::Clipboard));
    assert_eq!(host.collapsed_width(FeatureId::Clipboard), None);
    assert_eq!(rec.errors().len(), 1);
}
