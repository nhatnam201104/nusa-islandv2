//! Feature `demo` (nền chung Q5): dữ liệu giả để kiểm khung trong headless và Broadway khi chưa có
//! dữ liệu thật. Chỉ biên dịch ở bản debug (`debug_assertions`), chỉ đăng ký khi `NUSA_DEMO=1`.
//!
//! Cấp màn riêng `demo` (500 × 220) để kiểm nội dung, thanh tab và cross-fade mà vẫn giữ đủ
//! 6 tab chưa làm của Q4 ở trạng thái mờ.

pub mod protocol;
pub mod view;

use std::cell::RefCell;
use std::rc::Rc;

use self::protocol::{DemoIn, DemoShortIn};
use super::{
    ActivityKind, ActivityUpdate, CollapsedParts, Contributions, Feature, FeatureId, FeatureIn,
    HomeSlot, Ports,
};
use crate::metrics::View;

pub const PREFIX: &str = "demo";
pub const SHORT_NAME: &str = "demo-short";
const ENV: &str = "NUSA_DEMO";

/// `NUSA_DEMO=1` trong môi trường của tiến trình (extension kế thừa môi trường của gnome-shell).
pub fn is_enabled() -> bool {
    std::env::var_os(ENV).is_some_and(|v| v == "1")
}

#[derive(Default)]
pub struct Demo {
    ports: RefCell<Option<Ports>>,
    on_fill: Option<Rc<dyn Fn(HomeSlot, bool)>>,
}

impl Demo {
    pub fn with_fill(on_fill: Rc<dyn Fn(HomeSlot, bool)>) -> Self {
        Self {
            ports: RefCell::new(None),
            on_fill: Some(on_fill),
        }
    }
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
            DemoIn::Activity { on } => (ports.activity)(ActivityUpdate {
                on,
                kind: ActivityKind::Long,
            }),
            DemoIn::Show { view } => (ports.select)(view),
            DemoIn::Fill { slot, on } => {
                if let Some(fill) = &self.on_fill {
                    fill(slot, on);
                }
            }
        }
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Demo],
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

/// Chủ activity ngắn riêng cho `demo` (T9), tách ô trên `ActivityBoard` khỏi activity dài của [`Demo`].
#[derive(Default)]
pub struct DemoShort {
    ports: RefCell<Option<Ports>>,
}

impl Feature for DemoShort {
    fn id(&self) -> FeatureId {
        FeatureId::DemoShort
    }

    fn start(&self, ports: Ports) {
        self.ports.replace(Some(ports));
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::DemoShort(DemoShortIn::Activity { on, ms }) = *msg else {
            return;
        };
        if let Some(ports) = self.ports.borrow().clone() {
            (ports.activity)(ActivityUpdate {
                on,
                kind: ActivityKind::Short { ms },
            });
        }
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: Vec::new(),
            home_slots: Vec::new(),
            collapsed: true,
        }
    }

    fn build_collapsed(&self) -> Option<CollapsedParts> {
        Some(view::collapsed_short())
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
        demo.on_message(&FeatureIn::Demo(DemoIn::Activity { on: true }));
        let short_seen = Rc::new(RefCell::new(Vec::new()));
        let rec = Rc::clone(&short_seen);
        let short = DemoShort::default();
        short.start(Ports {
            send: Rc::new(|_| {}),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(move |u| rec.borrow_mut().push(u)),
            select: Rc::new(|_| {}),
        });
        short.on_message(&FeatureIn::DemoShort(DemoShortIn::Activity {
            on: true,
            ms: 1500,
        }));
        assert_eq!(
            *seen.activity.borrow(),
            [ActivityUpdate {
                on: true,
                kind: ActivityKind::Long
            }]
        );
        assert_eq!(
            *short_seen.borrow(),
            [ActivityUpdate {
                on: true,
                kind: ActivityKind::Short { ms: 1500 }
            }]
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
    fn fill_message_invokes_slot_callback() {
        let filled = Rc::new(RefCell::new(Vec::new()));
        let rec = Rc::clone(&filled);
        let demo = Demo::with_fill(Rc::new(move |slot, on| rec.borrow_mut().push((slot, on))));
        demo.start(Ports {
            send: Rc::new(|_| {}),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(|_| {}),
            select: Rc::new(|_| {}),
        });
        demo.on_message(&FeatureIn::Demo(DemoIn::Fill {
            slot: HomeSlot::Mixer,
            on: true,
        }));
        demo.on_message(&FeatureIn::Demo(DemoIn::Fill {
            slot: HomeSlot::Mixer,
            on: false,
        }));
        assert_eq!(
            *filled.borrow(),
            [(HomeSlot::Mixer, true), (HomeSlot::Mixer, false)]
        );
    }

    #[test]
    fn contributes_demo_view_and_collapsed_content() {
        let c = Demo::default().contributions();
        assert_eq!(c.views, [View::Demo]);
        assert!(c.collapsed);
    }
}
