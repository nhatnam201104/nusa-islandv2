//! Feature `tray` (Mốc 6b: Khay giữ tệp kéo-thả tạm).
//!
//! - Đăng ký màn `View::Tray` (`561 × 153 px` @ 1,25×), không chiếm ô Home hay dạng thu gọn.
//! - Tuần tự hoá SQLite qua [`TrayService`] (`gio::spawn_blocking` trên main loop GLib).
//! - Tuyệt đối không giữ borrow `RefCell` khi gọi bất kỳ closure `Ports` hoặc listener `view/` nào,
//!   và tuyệt đối không gửi đường dẫn/tên tệp ra stdout (`TrayOut::Status` chỉ mang `count`) hay log `info+`.

mod db;
pub mod protocol;
mod service;
mod state;
mod view;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::glib;

use self::db::{TrayItem, default_db_path};
use self::protocol::{TrayIn, TrayOut};
use self::service::{DbJob, TrayService};
use self::state::{TrayEffect, TrayEvent, TrayState};
use super::{Contributions, Feature, FeatureId, FeatureIn, FeatureOut, Ports};
use crate::metrics::View;
use crate::protocol::LogLevel;

/// Tiền tố tên tin của feature: `tray.<tên>` (nền chung Q1).
pub const PREFIX: &str = "tray";

type StateListener = Rc<dyn Fn(&TrayViewSnapshot)>;

/// Ảnh chụp dữ liệu cho lớp `view/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::tray) struct TrayViewSnapshot {
    pub items: Vec<TrayItem>,
    pub enabled: bool,
    pub loaded: bool,
}

impl TrayViewSnapshot {
    fn from_state(state: &TrayState) -> Self {
        Self {
            items: state.items.clone(),
            enabled: state.enabled,
            loaded: state.loaded,
        }
    }
}

#[derive(Default)]
struct TrayInner {
    state: TrayState,
    ports: Option<Ports>,
    service: Option<Rc<TrayService>>,
    state_listeners: Vec<StateListener>,
}

/// Feature khay tệp kéo-thả (`View::Tray`).
#[derive(Clone, Default)]
pub struct Tray {
    inner: Rc<RefCell<TrayInner>>,
}

impl Tray {
    pub fn new() -> Self {
        Self::default()
    }

    pub(in crate::feature::tray) fn view_snapshot(&self) -> TrayViewSnapshot {
        TrayViewSnapshot::from_state(&self.inner.borrow().state)
    }

    pub(in crate::feature::tray) fn on_state_change(
        &self,
        cb: impl Fn(&TrayViewSnapshot) + 'static,
    ) {
        self.inner.borrow_mut().state_listeners.push(Rc::new(cb));
    }

    pub(in crate::feature::tray) fn add_uris(&self, uris: Vec<String>) {
        dispatch_event(&self.inner, TrayEvent::AddUris { uris });
    }

    pub(in crate::feature::tray) fn delete_item(&self, id: i64) {
        dispatch_event(&self.inner, TrayEvent::DeleteItem(id));
    }

    pub(in crate::feature::tray) fn clear(&self) {
        dispatch_event(&self.inner, TrayEvent::Clear);
    }

    fn start_with_db_path(&self, ports: Ports, db_path: PathBuf) {
        let (should_init_service, count_now, ports_clone) = {
            let mut guard = self.inner.borrow_mut();
            guard.ports = Some(ports.clone());
            let should_init =
                guard.service.is_none() && glib::MainContext::ref_thread_default().is_owner();
            (should_init, guard.state.items.len(), ports)
        };

        if !should_init_service {
            (ports_clone.send)(FeatureOut::Tray(TrayOut::Status { count: count_now }));
            return;
        }

        let weak_ev: Weak<RefCell<TrayInner>> = Rc::downgrade(&self.inner);
        let weak_log: Weak<RefCell<TrayInner>> = Rc::downgrade(&self.inner);
        let svc = Rc::new(TrayService::new(
            db_path,
            Rc::new(move |ev| {
                if let Some(inner) = weak_ev.upgrade() {
                    dispatch_event(&inner, ev);
                }
            }),
            Rc::new(move |level, msg| {
                if let Some(inner) = weak_log.upgrade() {
                    emit_log(&inner, level, msg);
                }
            }),
        ));

        self.inner.borrow_mut().service = Some(Rc::clone(&svc));
        svc.enqueue(DbJob::Load);
    }
}

impl Feature for Tray {
    fn id(&self) -> FeatureId {
        FeatureId::Tray
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Tray],
            home_slots: Vec::new(),
            collapsed: false,
        }
    }

    fn start(&self, ports: Ports) {
        self.start_with_db_path(ports, default_db_path());
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Tray(tray_msg) = msg else {
            return;
        };
        let event = match tray_msg {
            TrayIn::DndHover { active } => TrayEvent::DndHover { active: *active },
            TrayIn::Config { enabled, max_items } => TrayEvent::SetConfig {
                enabled: *enabled,
                max_items: *max_items,
            },
            TrayIn::AddUris { uris } => TrayEvent::AddUris { uris: uris.clone() },
            TrayIn::Clear => TrayEvent::Clear,
        };
        dispatch_event(&self.inner, event);
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        match view {
            View::Tray => Some(view::build(self)),
            _ => None,
        }
    }
}

fn dispatch_event(inner: &Rc<RefCell<TrayInner>>, event: TrayEvent) {
    let now = now_wall_ms();
    let (effects, ports, service, snapshot, listeners) = {
        let mut guard = inner.borrow_mut();
        let prev = std::mem::take(&mut guard.state);
        let (next, effects) = prev.apply(event, now);
        let notify = effects
            .iter()
            .any(|fx| matches!(fx, TrayEffect::NotifyView));
        let snapshot = notify.then(|| TrayViewSnapshot::from_state(&next));
        let listeners = if notify {
            guard.state_listeners.clone()
        } else {
            Vec::new()
        };
        guard.state = next;
        (
            effects,
            guard.ports.clone(),
            guard.service.clone(),
            snapshot,
            listeners,
        )
    };

    for effect in effects {
        match effect {
            TrayEffect::DbLoad => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Load);
                }
            }
            TrayEffect::DbAddUris {
                uris,
                now_ms,
                max_items,
            } => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::AddUris {
                        uris,
                        now_ms,
                        max_items,
                    });
                }
            }
            TrayEffect::DbPrune { max_items } => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Prune { max_items });
                }
            }
            TrayEffect::DbDelete(id) => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Delete(id));
                }
            }
            TrayEffect::DbClear => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Clear);
                }
            }
            TrayEffect::SelectView(view) => {
                if let Some(ref p) = ports {
                    (p.select)(view);
                }
            }
            TrayEffect::SendStatus { count } => {
                if let Some(ref p) = ports {
                    (p.send)(FeatureOut::Tray(TrayOut::Status { count }));
                }
            }
            TrayEffect::NotifyView => {}
        }
    }

    if let Some(ref snap) = snapshot {
        for cb in listeners {
            cb(snap);
        }
    }
}

fn emit_log(inner: &Rc<RefCell<TrayInner>>, level: LogLevel, msg: String) {
    let ports = { inner.borrow().ports.clone() };
    if let Some(p) = ports {
        (p.log)(level, msg);
    }
}

fn now_wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::HomeSlot;
    use gtk::gio::prelude::FileExt;
    use std::fs;
    use std::time::Duration;

    struct TestPorts {
        ports: Ports,
        sent: Rc<RefCell<Vec<FeatureOut>>>,
        logs: Rc<RefCell<Vec<(LogLevel, String)>>>,
        selected: Rc<RefCell<Vec<View>>>,
    }

    fn make_ports() -> TestPorts {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::new(RefCell::new(Vec::new()));
        let selected = Rc::new(RefCell::new(Vec::new()));
        let (sent_c, logs_c, sel_c) = (Rc::clone(&sent), Rc::clone(&logs), Rc::clone(&selected));
        let ports = Ports {
            send: Rc::new(move |msg| sent_c.borrow_mut().push(msg)),
            log: Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            activity: Rc::new(|_| {}),
            select: Rc::new(move |v| sel_c.borrow_mut().push(v)),
        };
        TestPorts {
            ports,
            sent,
            logs,
            selected,
        }
    }

    #[test]
    fn contributions_and_reentrant_ports_are_safe() {
        let tray = Tray::new();
        let c = tray.contributions();
        assert_eq!(c.views, vec![View::Tray]);
        assert!(c.home_slots.is_empty());
        assert!(!c.collapsed);
        assert_eq!(tray.collapsed_width(), None);
        assert!(tray.build_collapsed().is_none());
        assert!(tray.build_collapsed_bar().is_none());
        assert!(tray.build_home_slot(HomeSlot::Media).is_none());

        let TestPorts {
            ports,
            sent,
            logs,
            selected,
        } = make_ports();
        let tray_c = tray.clone();
        let reentrant_ports = Ports {
            send: Rc::new(move |msg| {
                let _ = tray_c.view_snapshot();
                (ports.send)(msg);
            }),
            log: ports.log,
            activity: ports.activity,
            select: {
                let tray_s = tray.clone();
                Rc::new(move |view| {
                    let _ = tray_s.view_snapshot();
                    (ports.select)(view);
                })
            },
        };
        tray.inner.borrow_mut().ports = Some(reentrant_ports);

        let snap_counts = Rc::new(RefCell::new(Vec::new()));
        let snap_cb = Rc::clone(&snap_counts);
        tray.on_state_change(move |s| snap_cb.borrow_mut().push(s.items.len()));

        dispatch_event(
            &tray.inner,
            TrayEvent::Loaded(vec![TrayItem {
                id: 1,
                uri: "file:///tmp/secret-private-doc.pdf".into(),
                display_name: "secret-private-doc.pdf".into(),
                mime_type: "application/pdf".into(),
                added_at_ms: 10,
            }]),
        );
        assert_eq!(*snap_counts.borrow(), vec![1]);
        assert_eq!(
            *sent.borrow(),
            vec![FeatureOut::Tray(TrayOut::Status { count: 1 })]
        );

        // DndHover(true) gọi (ports.select)(View::Tray) khi enabled = true.
        tray.on_message(&FeatureIn::Tray(TrayIn::DndHover { active: true }));
        assert_eq!(*selected.borrow(), vec![View::Tray]);

        // Tắt enabled -> DndHover(true) không chọn View::Tray nữa.
        tray.on_message(&FeatureIn::Tray(TrayIn::Config {
            enabled: false,
            max_items: 50,
        }));
        tray.on_message(&FeatureIn::Tray(TrayIn::DndHover { active: true }));
        assert_eq!(*selected.borrow(), vec![View::Tray]);

        // Privacy: logs không bao giờ chứa đường dẫn/tên tệp hoặc mức > Debug.
        assert!(logs.borrow().iter().all(|(lvl, msg)| {
            *lvl == LogLevel::Debug && !msg.contains("secret-private-doc")
        }));

        // Tin không thuộc tray bị bỏ qua an toàn.
        tray.on_message(&FeatureIn::Test {
            to: FeatureId::Tray,
            n: 1,
        });
    }

    #[test]
    fn start_loads_adds_and_clears_over_main_context() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("nusa-tray-mod-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let sample_file = dir.join("private-notes.txt");
        fs::write(&sample_file, b"payload").unwrap();
        let sample_uri = gtk::gio::File::for_path(&sample_file).uri().to_string();
        let db_path = dir.join("tray.db");

        let ctx = glib::MainContext::new();
        let tray = Tray::new();
        let TestPorts {
            ports,
            sent,
            logs,
            selected,
        } = make_ports();

        ctx.with_thread_default(|| {
            let main_loop = glib::MainLoop::new(Some(&ctx), false);
            tray.start_with_db_path(ports, db_path);

            tray.on_message(&FeatureIn::Tray(TrayIn::Config {
                enabled: true,
                max_items: 60,
            }));
            tray.on_message(&FeatureIn::Tray(TrayIn::DndHover { active: true }));
            tray.on_message(&FeatureIn::Tray(TrayIn::AddUris {
                uris: vec![sample_uri],
            }));

            let tray_c = tray.clone();
            let ml = main_loop.clone();
            ctx.spawn_local(async move {
                for _ in 0..100 {
                    if !tray_c.view_snapshot().items.is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                assert_eq!(tray_c.view_snapshot().items.len(), 1);
                tray_c.on_message(&FeatureIn::Tray(TrayIn::Clear));

                for _ in 0..100 {
                    if tray_c.view_snapshot().items.is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });

            main_loop.run();
        })
        .expect("MainContext");

        assert!(tray.view_snapshot().loaded);
        assert!(tray.view_snapshot().items.is_empty());
        assert_eq!(*selected.borrow(), vec![View::Tray]);
        assert_eq!(
            *sent.borrow(),
            vec![
                FeatureOut::Tray(TrayOut::Status { count: 0 }),
                FeatureOut::Tray(TrayOut::Status { count: 1 }),
                FeatureOut::Tray(TrayOut::Status { count: 0 }),
            ]
        );
        assert!(logs.borrow().is_empty());

        let _ = fs::remove_dir_all(dir);
    }
}
