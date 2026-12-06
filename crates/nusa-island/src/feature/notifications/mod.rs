//! Feature `notifications` (tab `"Thông báo"` đồng bộ 2 chiều với GNOME `Main.messageTray`).
//!
//! - Đăng ký màn `View::Notifications` (`625 × 248 px` @ 1,25×) và banner thu gọn rộng `390 px`.
//! - Tuyệt đối không giữ borrow `RefCell` khi gọi bất kỳ closure `Ports` hoặc listener `view/` nào,
//!   và không ghi tiêu đề/nội dung thông báo ra log ở mức `info+`.

pub mod protocol;
mod state;
mod view;

use std::cell::RefCell;
use std::rc::Rc;

use self::protocol::NotificationItem;
use self::state::{NotificationsEffect, NotificationsEvent, NotificationsState};
use super::{Contributions, Feature, FeatureId, FeatureIn, FeatureOut, Ports};
use crate::metrics::{OSD_COLLAPSED_WIDTH, View};

/// Tiền tố tên tin của feature: `notifications.<tên>`.
pub const PREFIX: &str = "notifications";

type ViewListener = Rc<dyn Fn(&NotificationsViewSnapshot)>;
type BannerListener = Rc<dyn Fn(&NotificationsBannerSnapshot)>;

/// Ảnh chụp danh sách cho màn `View::Notifications`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::notifications) struct NotificationsViewSnapshot {
    pub items: Vec<NotificationItem>,
    pub dnd: bool,
    pub enabled: bool,
    pub has_clearable: bool,
}

impl NotificationsViewSnapshot {
    fn from_state(state: &NotificationsState) -> Self {
        Self {
            items: state.items.clone(),
            dnd: state.dnd,
            enabled: state.enabled,
            has_clearable: state.has_clearable_items(),
        }
    }
}

/// Ảnh chụp banner cho dạng thu gọn `390 × 43 px`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::notifications) struct NotificationsBannerSnapshot {
    pub item: Option<NotificationItem>,
}

#[derive(Default)]
struct NotificationsInner {
    state: NotificationsState,
    ports: Option<Ports>,
    view_listeners: Vec<ViewListener>,
    banner_listeners: Vec<BannerListener>,
}

/// Feature xem và quản lý thông báo GNOME (`View::Notifications`).
#[derive(Clone, Default)]
pub struct Notifications {
    inner: Rc<RefCell<NotificationsInner>>,
}

impl Notifications {
    pub fn new() -> Self {
        Self::default()
    }

    pub(in crate::feature::notifications) fn view_snapshot(&self) -> NotificationsViewSnapshot {
        NotificationsViewSnapshot::from_state(&self.inner.borrow().state)
    }

    pub(in crate::feature::notifications) fn banner_snapshot(&self) -> NotificationsBannerSnapshot {
        NotificationsBannerSnapshot {
            item: self.inner.borrow().state.latest_banner.clone(),
        }
    }

    pub(in crate::feature::notifications) fn on_view_change(
        &self,
        cb: impl Fn(&NotificationsViewSnapshot) + 'static,
    ) {
        self.inner.borrow_mut().view_listeners.push(Rc::new(cb));
    }

    pub(in crate::feature::notifications) fn on_banner_change(
        &self,
        cb: impl Fn(&NotificationsBannerSnapshot) + 'static,
    ) {
        self.inner.borrow_mut().banner_listeners.push(Rc::new(cb));
    }

    pub(in crate::feature::notifications) fn activate_item(&self, id: u64) {
        dispatch_event(&self.inner, NotificationsEvent::ClickRow(id));
    }

    pub(in crate::feature::notifications) fn dismiss_item(&self, id: u64) {
        dispatch_event(&self.inner, NotificationsEvent::DismissRow(id));
    }

    pub(in crate::feature::notifications) fn clear_all(&self) {
        dispatch_event(&self.inner, NotificationsEvent::ClearAll);
    }

    pub(in crate::feature::notifications) fn toggle_dnd(&self) {
        dispatch_event(&self.inner, NotificationsEvent::ToggleDnd);
    }
}

fn dispatch_event(inner: &Rc<RefCell<NotificationsInner>>, event: NotificationsEvent) {
    let (effects, ports, view_snap, view_listeners, banner_snap, banner_listeners) = {
        let mut guard = inner.borrow_mut();
        let prev = std::mem::take(&mut guard.state);
        let (next, effects) = prev.apply(event);
        guard.state = next;

        let need_view = effects
            .iter()
            .any(|e| matches!(e, NotificationsEffect::NotifyView));
        let need_banner = effects
            .iter()
            .any(|e| matches!(e, NotificationsEffect::NotifyBanner));

        let view_snap = need_view.then(|| NotificationsViewSnapshot::from_state(&guard.state));
        let view_listeners = if need_view {
            guard.view_listeners.clone()
        } else {
            Vec::new()
        };
        let banner_snap = need_banner.then(|| NotificationsBannerSnapshot {
            item: guard.state.latest_banner.clone(),
        });
        let banner_listeners = if need_banner {
            guard.banner_listeners.clone()
        } else {
            Vec::new()
        };
        let ports = guard.ports.clone();
        (
            effects,
            ports,
            view_snap,
            view_listeners,
            banner_snap,
            banner_listeners,
        )
    };

    for effect in effects {
        match effect {
            NotificationsEffect::Send(msg) => {
                if let Some(ref ports) = ports {
                    (ports.send)(FeatureOut::Notifications(msg));
                }
            }
            NotificationsEffect::Activity(update) => {
                if let Some(ref ports) = ports {
                    (ports.activity)(update);
                }
            }
            NotificationsEffect::NotifyView | NotificationsEffect::NotifyBanner => {}
        }
    }

    if let Some(snap) = view_snap {
        for listener in view_listeners {
            listener(&snap);
        }
    }
    if let Some(snap) = banner_snap {
        for listener in banner_listeners {
            listener(&snap);
        }
    }
}

impl Feature for Notifications {
    fn id(&self) -> FeatureId {
        FeatureId::Notifications
    }

    fn start(&self, ports: Ports) {
        self.inner.borrow_mut().ports = Some(ports);
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Notifications(nmsg) = msg else {
            return;
        };
        dispatch_event(&self.inner, NotificationsEvent::Inbound(nmsg.clone()));
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Notifications],
            home_slots: Vec::new(),
            collapsed: true,
        }
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        match view {
            View::Notifications => Some(view::build_view(self)),
            _ => None,
        }
    }

    fn collapsed_width(&self) -> Option<f64> {
        Some(OSD_COLLAPSED_WIDTH)
    }

    fn build_collapsed_bar(&self) -> Option<gtk::Widget> {
        Some(view::build_collapsed(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::{ActivityKind, ActivityUpdate};
    use protocol::{NotificationUrgency, NotificationsIn, NotificationsOut};

    struct TestHarness {
        ports: Ports,
        sent: Rc<RefCell<Vec<FeatureOut>>>,
        activities: Rc<RefCell<Vec<ActivityUpdate>>>,
    }

    fn test_ports() -> TestHarness {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let activities = Rc::new(RefCell::new(Vec::new()));
        let sent_c = Rc::clone(&sent);
        let act_c = Rc::clone(&activities);
        let ports = Ports {
            send: Rc::new(move |m| sent_c.borrow_mut().push(m)),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(move |a| act_c.borrow_mut().push(a)),
            select: Rc::new(|_| {}),
        };
        TestHarness {
            ports,
            sent,
            activities,
        }
    }

    #[test]
    fn lifecycle_handles_incoming_click_dismiss_clear_and_dnd_without_borrows() {
        let notif = Notifications::new();
        assert_eq!(notif.id(), FeatureId::Notifications);
        assert_eq!(
            notif.contributions(),
            Contributions {
                views: vec![View::Notifications],
                home_slots: Vec::new(),
                collapsed: true,
            }
        );
        assert_eq!(notif.collapsed_width(), Some(OSD_COLLAPSED_WIDTH));

        let view_updates = Rc::new(RefCell::new(0usize));
        let banner_updates = Rc::new(RefCell::new(0usize));
        let vu = Rc::clone(&view_updates);
        let bu = Rc::clone(&banner_updates);
        notif.on_view_change(move |_| *vu.borrow_mut() += 1);
        notif.on_banner_change(move |_| *bu.borrow_mut() += 1);

        let TestHarness {
            ports,
            sent,
            activities,
        } = test_ports();
        notif.start(ports);

        notif.on_message(&FeatureIn::Notifications(NotificationsIn::Incoming {
            item: NotificationItem {
                id: 11,
                app_name: "System".to_owned(),
                icon: Some("dialog-information-symbolic".to_owned()),
                title: "Cập nhật".to_owned(),
                body: "Đã sẵn sàng".to_owned(),
                timestamp_ms: 10_000,
                urgency: NotificationUrgency::Normal,
                resident: false,
            },
        }));

        assert_eq!(notif.view_snapshot().items.len(), 1);
        assert_eq!(notif.banner_snapshot().item.as_ref().map(|i| i.id), Some(11));
        assert_eq!(*view_updates.borrow(), 1);
        assert_eq!(*banner_updates.borrow(), 1);
        assert_eq!(
            activities.borrow().as_slice(),
            [ActivityUpdate {
                on: true,
                kind: ActivityKind::Short {
                    ms: state::SHORT_BANNER_MS
                }
            }]
        );

        notif.activate_item(11);
        assert!(notif.view_snapshot().items.is_empty());
        assert_eq!(
            sent.borrow().as_slice(),
            [FeatureOut::Notifications(NotificationsOut::Activate { id: 11 })]
        );

        notif.toggle_dnd();
        assert!(notif.view_snapshot().dnd);
        assert_eq!(
            sent.borrow().last(),
            Some(&FeatureOut::Notifications(NotificationsOut::SetDnd {
                dnd: true
            }))
        );

        notif.dismiss_item(22);
        notif.clear_all();
        assert_eq!(
            &sent.borrow()[2..],
            [
                FeatureOut::Notifications(NotificationsOut::Dismiss { id: 22 }),
                FeatureOut::Notifications(NotificationsOut::Clear),
            ]
        );
    }
}
