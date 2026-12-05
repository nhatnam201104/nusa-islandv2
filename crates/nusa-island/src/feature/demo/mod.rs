//! Feature `demo` (nền chung Q5): dữ liệu giả để kiểm khung trong headless và Broadway khi chưa có
//! dữ liệu thật. Chỉ biên dịch ở bản debug (`debug_assertions`), chỉ đăng ký khi `NUSA_DEMO=1`.
//!
//! Tạm mượn hai màn chưa có chủ (`calendar`, `tray`, chờ mốc 6+) để kiểm nội dung và cross-fade
//! giữa hai cỡ khác nhau (nền chung T5).

pub mod protocol;
mod view;

use std::cell::RefCell;

use self::protocol::DemoIn;
use super::{
    ActivityKind, ActivityUpdate, CollapsedParts, Contributions, Feature, FeatureId, FeatureIn,
    Ports,
};
use crate::metrics::View;

pub const PREFIX: &str = "demo";
const ENV: &str = "NUSA_DEMO";

/// `NUSA_DEMO=1` trong môi trường của tiến trình (extension kế thừa môi trường của gnome-shell).
pub fn is_enabled() -> bool {
    std::env::var_os(ENV).is_some_and(|v| v == "1")
}

#[derive(Default)]
pub struct Demo {
    ports: RefCell<Option<Ports>>,
}

impl Feature for Demo {
    fn id(&self) -> FeatureId {
        FeatureId::Demo
    }

    fn start(&self, ports: Ports) {
        self.ports.replace(Some(ports));
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Demo(msg) = msg else {
            return;
        };
        let Some(ports) = self.ports.borrow().clone() else {
            return;
        };
        match *msg {
            DemoIn::Activity { on, ms } => (ports.activity)(ActivityUpdate {
                on,
                kind: ms.map_or(ActivityKind::Long, |ms| ActivityKind::Short { ms }),
            }),
            DemoIn::Show { view } => (ports.select)(view),
        }
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Calendar, View::Tray],
            home_slots: Vec::new(),
            collapsed: true,
        }
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        Some(view::panel(view))
    }

    fn build_collapsed(&self) -> Option<CollapsedParts> {
        Some(view::collapsed())
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    struct Seen {
        activity: RefCell<Vec<ActivityUpdate>>,
        selected: RefCell<Vec<View>>,
    }

    fn started() -> (Demo, Rc<Seen>) {
        let seen = Rc::new(Seen::default());
        let (a, s) = (Rc::clone(&seen), Rc::clone(&seen));
        let demo = Demo::default();
        demo.start(Ports {
            send: Rc::new(|_| {}),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(move |u| a.activity.borrow_mut().push(u)),
            select: Rc::new(move |v| s.selected.borrow_mut().push(v)),
        });
        (demo, seen)
    }

    #[test]
    fn activity_message_becomes_long_or_short_activity() {
        let (demo, seen) = started();
        demo.on_message(&FeatureIn::Demo(DemoIn::Activity { on: true, ms: None }));
        demo.on_message(&FeatureIn::Demo(DemoIn::Activity {
            on: true,
            ms: Some(1500),
        }));
        assert_eq!(
            *seen.activity.borrow(),
            [
                ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Long
                },
                ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Short { ms: 1500 }
                },
            ]
        );
    }

    #[test]
    fn show_message_asks_for_the_view() {
        let (demo, seen) = started();
        demo.on_message(&FeatureIn::Demo(DemoIn::Show { view: View::Tray }));
        assert_eq!(*seen.selected.borrow(), [View::Tray]);
    }

    #[test]
    fn messages_before_start_are_ignored() {
        Demo::default().on_message(&FeatureIn::Demo(DemoIn::Show { view: View::Tray }));
    }

    #[test]
    fn contributes_two_unowned_views_and_collapsed_content() {
        let c = Demo::default().contributions();
        assert_eq!(c.views, [View::Calendar, View::Tray]);
        assert!(c.collapsed);
    }
}
