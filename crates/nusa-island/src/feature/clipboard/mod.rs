//! Feature `clipboard` (lịch sử clipboard, Mốc 4).
//!
//! - Đăng ký màn `View::Files` (`625 × 225 px` @ 1,25×), không chiếm ô Home hay dạng thu gọn.
//! - Tuần tự hoá SQLite qua [`ClipboardService`] (`gio::spawn_blocking` trên main loop GLib).
//! - Tuyệt đối không giữ borrow `RefCell` khi gọi bất kỳ closure `Ports` hoặc listener `view/` nào,
//!   và không ghi nội dung clipboard ra log trên mức `LogLevel::Debug`.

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

use self::db::{ClipboardEntry, default_db_path};
use self::protocol::ClipboardIn;
use self::service::{ClipboardService, DbJob};
use self::state::{ClipboardEffect, ClipboardEvent, ClipboardState};
use super::{Contributions, Feature, FeatureId, FeatureIn, FeatureOut, Ports, ViewTarget};
use crate::metrics::View;
use crate::protocol::LogLevel;

/// Tiền tố tên tin của feature: `clipboard.<tên>` (nền chung Q1).
pub const PREFIX: &str = "clipboard";

/// Trạng thái hiển thị của feature `clipboard` cho lớp `view/` quản lý focus `gtk::Entry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::feature::clipboard) struct ClipboardLifecycle {
    pub visible: bool,
    pub files_active: bool,
}

type StateListener = Rc<dyn Fn(&ClipboardViewSnapshot)>;
type LifecycleListener = Rc<dyn Fn(ClipboardLifecycle)>;

/// Ảnh chụp dữ liệu an toàn cho lớp `view/` (đã lọc theo `query`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::clipboard) struct ClipboardViewSnapshot {
    pub entries: Vec<ClipboardEntry>,
    pub query: String,
    pub has_unpinned: bool,
    pub loaded: bool,
}

impl ClipboardViewSnapshot {
    fn from_state(state: &ClipboardState) -> Self {
        Self {
            entries: state.filtered_entries().into_iter().cloned().collect(),
            query: state.query.clone(),
            has_unpinned: state.has_unpinned(),
            loaded: state.loaded,
        }
    }
}

struct ClipboardInner {
    state: ClipboardState,
    ports: Option<Ports>,
    service: Option<Rc<ClipboardService>>,
    lifecycle: ClipboardLifecycle,
    state_listeners: Vec<StateListener>,
    lifecycle_listeners: Vec<LifecycleListener>,
}

impl Default for ClipboardInner {
    fn default() -> Self {
        Self {
            state: ClipboardState::new(),
            ports: None,
            service: None,
            lifecycle: ClipboardLifecycle {
                visible: true,
                files_active: false,
            },
            state_listeners: Vec::new(),
            lifecycle_listeners: Vec::new(),
        }
    }
}

/// Feature lịch sử clipboard cho tab `"Clipboard"` (`View::Files`).
#[derive(Clone, Default)]
pub struct Clipboard {
    inner: Rc<RefCell<ClipboardInner>>,
}

impl Clipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub(in crate::feature::clipboard) fn view_snapshot(&self) -> ClipboardViewSnapshot {
        ClipboardViewSnapshot::from_state(&self.inner.borrow().state)
    }

    pub(in crate::feature::clipboard) fn lifecycle(&self) -> ClipboardLifecycle {
        self.inner.borrow().lifecycle
    }

    pub(in crate::feature::clipboard) fn on_state_change(
        &self,
        cb: impl Fn(&ClipboardViewSnapshot) + 'static,
    ) {
        self.inner.borrow_mut().state_listeners.push(Rc::new(cb));
    }

    pub(in crate::feature::clipboard) fn on_lifecycle_change(
        &self,
        cb: impl Fn(ClipboardLifecycle) + 'static,
    ) {
        self.inner
            .borrow_mut()
            .lifecycle_listeners
            .push(Rc::new(cb));
    }

    pub(in crate::feature::clipboard) fn set_query(&self, query: String) {
        dispatch_event(&self.inner, ClipboardEvent::SetQuery(query));
    }

    pub(in crate::feature::clipboard) fn select_entry(&self, id: i64) {
        dispatch_event(&self.inner, ClipboardEvent::SelectEntry(id));
    }

    pub(in crate::feature::clipboard) fn toggle_pin(&self, id: i64) {
        dispatch_event(&self.inner, ClipboardEvent::TogglePin(id));
    }

    pub(in crate::feature::clipboard) fn delete_entry(&self, id: i64) {
        dispatch_event(&self.inner, ClipboardEvent::DeleteEntry(id));
    }

    pub(in crate::feature::clipboard) fn clear_unpinned(&self) {
        dispatch_event(&self.inner, ClipboardEvent::ClearUnpinned);
    }

    fn start_with_db_path(&self, ports: Ports, db_path: PathBuf) {
        let should_init_service = {
            let mut guard = self.inner.borrow_mut();
            guard.ports = Some(ports);
            guard.lifecycle.visible = true;
            guard.service.is_none() && glib::MainContext::ref_thread_default().is_owner()
        };

        if !should_init_service {
            return;
        }

        let weak_ev: Weak<RefCell<ClipboardInner>> = Rc::downgrade(&self.inner);
        let weak_log: Weak<RefCell<ClipboardInner>> = Rc::downgrade(&self.inner);
        let svc = Rc::new(ClipboardService::new(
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

impl Feature for Clipboard {
    fn id(&self) -> FeatureId {
        FeatureId::Clipboard
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Files],
            home_slots: Vec::new(),
            collapsed: false,
        }
    }

    fn start(&self, ports: Ports) {
        self.start_with_db_path(ports, default_db_path());
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Clipboard(clip_msg) = msg else {
            return;
        };
        let event = match clip_msg {
            ClipboardIn::Copied { text } => ClipboardEvent::Copied { text: text.clone() },
            ClipboardIn::Config { max_items } => ClipboardEvent::SetConfig {
                max_items: *max_items,
            },
        };
        dispatch_event(&self.inner, event);
    }

    fn set_visible(&self, on: bool) {
        let (lifecycle, listeners) = {
            let mut guard = self.inner.borrow_mut();
            if guard.lifecycle.visible == on {
                return;
            }
            guard.lifecycle.visible = on;
            (guard.lifecycle, guard.lifecycle_listeners.clone())
        };
        for cb in listeners {
            cb(lifecycle);
        }
    }

    fn set_active(&self, target: ViewTarget, on: bool) {
        if target != ViewTarget::View(View::Files) {
            return;
        }
        let (lifecycle, listeners) = {
            let mut guard = self.inner.borrow_mut();
            if guard.lifecycle.files_active == on {
                return;
            }
            guard.lifecycle.files_active = on;
            (guard.lifecycle, guard.lifecycle_listeners.clone())
        };
        for cb in listeners {
            cb(lifecycle);
        }
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        match view {
            View::Files => Some(view::build(self)),
            _ => None,
        }
    }
}

fn dispatch_event(inner: &Rc<RefCell<ClipboardInner>>, event: ClipboardEvent) {
    let now = now_wall_ms();
    let (effects, ports, service, snapshot, listeners) = {
        let mut guard = inner.borrow_mut();
        let prev = std::mem::take(&mut guard.state);
        let (next, effects) = prev.apply(event, now);
        let notify = effects
            .iter()
            .any(|fx| matches!(fx, ClipboardEffect::NotifyView));
        let snapshot = notify.then(|| ClipboardViewSnapshot::from_state(&next));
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
            ClipboardEffect::DbLoad => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Load);
                }
            }
            ClipboardEffect::DbRecordCopy {
                content,
                now_ms,
                max_unpinned,
            } => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::RecordCopy {
                        content,
                        now_ms,
                        max_unpinned,
                    });
                }
            }
            ClipboardEffect::DbPrune { max_unpinned } => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Prune { max_unpinned });
                }
            }
            ClipboardEffect::DbSetPinned { id, pinned } => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::SetPinned { id, pinned });
                }
            }
            ClipboardEffect::DbDelete(id) => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::Delete(id));
                }
            }
            ClipboardEffect::DbClearUnpinned => {
                if let Some(ref svc) = service {
                    svc.enqueue(DbJob::ClearUnpinned);
                }
            }
            ClipboardEffect::SendWrite { text } => {
                if let Some(ref p) = ports {
                    (p.log)(
                        LogLevel::Debug,
                        format!("write requested (bytes={})", text.len()),
                    );
                    (p.send)(FeatureOut::Clipboard(protocol::ClipboardOut::Write { text }));
                }
            }
            ClipboardEffect::NotifyView => {}
        }
    }

    if let Some(ref snap) = snapshot {
        for cb in listeners {
            cb(snap);
        }
    }
}

fn emit_log(inner: &Rc<RefCell<ClipboardInner>>, level: LogLevel, msg: String) {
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
    use std::fs;
    use std::time::Duration;

    struct TestPorts {
        ports: Ports,
        sent: Rc<RefCell<Vec<FeatureOut>>>,
        logs: Rc<RefCell<Vec<(LogLevel, String)>>>,
    }

    fn make_ports() -> TestPorts {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::new(RefCell::new(Vec::new()));
        let (sent_c, logs_c) = (Rc::clone(&sent), Rc::clone(&logs));
        let ports = Ports {
            send: Rc::new(move |msg| sent_c.borrow_mut().push(msg)),
            log: Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            activity: Rc::new(|_| {}),
            select: Rc::new(|_| {}),
        };
        TestPorts { ports, sent, logs }
    }

    #[test]
    fn contributions_and_reentrant_callbacks_are_safe() {
        let clip = Clipboard::new();
        let c = clip.contributions();
        assert_eq!(c.views, vec![View::Files]);
        assert!(c.home_slots.is_empty());
        assert!(!c.collapsed);
        assert_eq!(clip.collapsed_width(), None);
        assert!(clip.build_collapsed().is_none());
        assert!(clip.build_collapsed_bar().is_none());
        assert!(clip.build_home_slot(HomeSlot::Media).is_none());

        let TestPorts { ports, sent, logs } = make_ports();
        let clip_c = clip.clone();
        let reentrant_ports = Ports {
            send: Rc::new(move |msg| {
                // Đọc lại snapshot & lifecycle ngay bên trong ports.send để chắc chắn không còn RefCell borrow.
                let _ = clip_c.view_snapshot();
                let _ = clip_c.lifecycle();
                (ports.send)(msg);
            }),
            log: ports.log,
            activity: ports.activity,
            select: ports.select,
        };
        clip.inner.borrow_mut().ports = Some(reentrant_ports);

        let lc_count = Rc::new(RefCell::new(0usize));
        let lc_cb = Rc::clone(&lc_count);
        let clip_lc = clip.clone();
        clip.on_lifecycle_change(move |_| {
            *lc_cb.borrow_mut() += 1;
            let _ = clip_lc.lifecycle();
        });

        clip.set_active(ViewTarget::View(View::Home), true);
        clip.set_active(ViewTarget::View(View::Files), true);
        clip.set_active(ViewTarget::View(View::Files), true); // no-op
        clip.set_visible(false);
        clip.set_visible(false); // no-op
        assert_eq!(*lc_count.borrow(), 2);

        let snap_seen = Rc::new(RefCell::new(Vec::new()));
        let snap_cb = Rc::clone(&snap_seen);
        clip.on_state_change(move |s| snap_cb.borrow_mut().push(s.entries.len()));

        dispatch_event(
            &clip.inner,
            ClipboardEvent::Loaded(vec![ClipboardEntry {
                id: 7,
                hash: "h".into(),
                content: "secret text".into(),
                preview: "secret text".into(),
                pinned: false,
                updated_at_ms: 100,
            }]),
        );
        assert_eq!(*snap_seen.borrow(), vec![1]);

        clip.select_entry(7);
        assert_eq!(
            *sent.borrow(),
            vec![FeatureOut::Clipboard(protocol::ClipboardOut::Write {
                text: "secret text".into()
            })]
        );
        // Privacy: log không bao giờ chứa nội dung clipboard hay mức > Debug.
        assert!(logs.borrow().iter().all(|(lvl, msg)| {
            *lvl == LogLevel::Debug && !msg.contains("secret text")
        }));

        clip.set_query("secret".into());
        assert_eq!(clip.view_snapshot().entries.len(), 1);

        // Tin không thuộc clipboard bị bỏ qua an toàn.
        clip.on_message(&FeatureIn::Test {
            to: FeatureId::Clipboard,
            n: 1,
        });
    }

    #[test]
    fn start_loads_and_persists_messages_over_main_context() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("nusa-clip-mod-{}-{nanos}", std::process::id()));
        let db_path = dir.join("clipboard.db");

        let ctx = glib::MainContext::new();
        let clip = Clipboard::new();
        let TestPorts { ports, sent, .. } = make_ports();

        ctx.with_thread_default(|| {
            let main_loop = glib::MainLoop::new(Some(&ctx), false);
            clip.start_with_db_path(ports, db_path);

            clip.on_message(&FeatureIn::Clipboard(ClipboardIn::Copied {
                text: "hello from extension".into(),
            }));
            clip.on_message(&FeatureIn::Clipboard(ClipboardIn::Config { max_items: 50 }));

            let clip_c = clip.clone();
            let ml = main_loop.clone();
            ctx.spawn_local(async move {
                for _ in 0..100 {
                    if !clip_c.view_snapshot().entries.is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                let id = clip_c.view_snapshot().entries[0].id;
                clip_c.toggle_pin(id);
                clip_c.select_entry(id);
                clip_c.clear_unpinned();
                clip_c.delete_entry(id);

                for _ in 0..100 {
                    if clip_c.view_snapshot().entries.is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });

            main_loop.run();
        })
        .expect("MainContext");

        assert!(clip.view_snapshot().loaded);
        assert!(clip.view_snapshot().entries.is_empty());
        assert_eq!(
            *sent.borrow(),
            vec![FeatureOut::Clipboard(protocol::ClipboardOut::Write {
                text: "hello from extension".into()
            })]
        );

        let _ = fs::remove_dir_all(dir);
    }
}
