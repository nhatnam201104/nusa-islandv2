//! Dịch vụ nền cho feature `clipboard` (Mốc 4): tuần tự hoá mọi tác vụ SQLite qua
//! `gio::spawn_blocking` được điều phối từ `glib::MainContext::ref_thread_default()`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::{gio, glib};

use super::db::{ClipboardDb, ClipboardEntry};
use super::state::ClipboardEvent;
use crate::protocol::LogLevel;

/// Các công việc SQLite được xếp hàng chạy tuần tự ngoài main thread.
#[derive(Debug, Clone)]
pub enum DbJob {
    Load,
    RecordCopy {
        content: String,
        now_ms: i64,
        max_unpinned: usize,
    },
    Prune {
        max_unpinned: usize,
    },
    SetPinned {
        id: i64,
        pinned: bool,
    },
    Delete(i64),
    ClearUnpinned,
}

impl DbJob {
    fn is_load(&self) -> bool {
        matches!(self, DbJob::Load)
    }
}

enum JobOutcome {
    Entries(Vec<ClipboardEntry>),
    OpenUnavailable,
    IoIssue,
}

struct ServiceInner {
    db_path: PathBuf,
    db: Option<ClipboardDb>,
    db_unavailable: bool,
    open_logged: bool,
    queue: VecDeque<DbJob>,
    in_flight: bool,
    cancelled: bool,
    on_event: Rc<dyn Fn(ClipboardEvent)>,
    on_log: Rc<dyn Fn(LogLevel, String)>,
}

/// Hàng đợi tuần tự cho các thao tác SQLite của feature `clipboard`.
pub struct ClipboardService {
    inner: Rc<RefCell<ServiceInner>>,
}

impl ClipboardService {
    pub fn new(
        db_path: PathBuf,
        on_event: Rc<dyn Fn(ClipboardEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ServiceInner {
                db_path,
                db: None,
                db_unavailable: false,
                open_logged: false,
                queue: VecDeque::new(),
                in_flight: false,
                cancelled: false,
                on_event,
                on_log,
            })),
        }
    }

    pub fn enqueue(&self, job: DbJob) {
        let unavailable_load = {
            let mut inner = self.inner.borrow_mut();
            if inner.cancelled {
                return;
            }
            if inner.db_unavailable {
                job.is_load()
            } else {
                inner.queue.push_back(job);
                false
            }
        };
        if unavailable_load {
            emit_event(&self.inner, ClipboardEvent::Loaded(Vec::new()));
            return;
        }
        pump(&self.inner);
    }
}

impl Drop for ClipboardService {
    fn drop(&mut self) {
        let mut inner = self.inner.borrow_mut();
        inner.cancelled = true;
        inner.queue.clear();
        inner.db = None;
    }
}

fn pump(inner: &Rc<RefCell<ServiceInner>>) {
    let ctx = glib::MainContext::ref_thread_default();
    if !ctx.is_owner() {
        return;
    }

    let (job, db_path, mut db_opt) = {
        let mut state = inner.borrow_mut();
        if state.cancelled || state.in_flight || state.db_unavailable {
            return;
        }
        let Some(job) = state.queue.pop_front() else {
            return;
        };
        state.in_flight = true;
        (job, state.db_path.clone(), state.db.take())
    };

    let is_load = job.is_load();
    let weak: Weak<RefCell<ServiceInner>> = Rc::downgrade(inner);

    ctx.spawn_local(async move {
        let handle = gio::spawn_blocking(move || {
            if db_opt.is_none() {
                match ClipboardDb::open(&db_path) {
                    Ok(opened) => db_opt = Some(opened),
                    Err(_) => return (None, JobOutcome::OpenUnavailable),
                }
            }
            let Some(ref mut db) = db_opt else {
                return (None, JobOutcome::OpenUnavailable);
            };
            let res = run_job(db, job);
            let outcome = match res {
                Ok(entries) => JobOutcome::Entries(entries),
                Err(_) => JobOutcome::IoIssue,
            };
            (db_opt, outcome)
        });

        let joined = handle.await;
        let Some(inner) = weak.upgrade() else {
            return;
        };

        let (event_to_emit, log_msg, should_pump) = {
            let mut state = inner.borrow_mut();
            state.in_flight = false;
            if state.cancelled {
                return;
            }
            match joined {
                Ok((returned_db, JobOutcome::Entries(entries))) => {
                    state.db = returned_db;
                    let ev = if is_load {
                        ClipboardEvent::Loaded(entries)
                    } else {
                        ClipboardEvent::DbSynced(entries)
                    };
                    (Some(ev), None, !state.queue.is_empty())
                }
                Ok((_, JobOutcome::OpenUnavailable)) => {
                    state.db = None;
                    state.db_unavailable = true;
                    state.queue.clear();
                    let msg = if !state.open_logged {
                        state.open_logged = true;
                        Some("clipboard db unavailable, keeping empty state".to_owned())
                    } else {
                        None
                    };
                    (Some(ClipboardEvent::Loaded(Vec::new())), msg, false)
                }
                Ok((returned_db, JobOutcome::IoIssue)) => {
                    state.db = returned_db;
                    let ev = is_load.then(|| ClipboardEvent::Loaded(Vec::new()));
                    (
                        ev,
                        Some("clipboard db operation skipped".to_owned()),
                        !state.queue.is_empty(),
                    )
                }
                Err(_) => {
                    let ev = is_load.then(|| ClipboardEvent::Loaded(Vec::new()));
                    (
                        ev,
                        Some("clipboard worker task interrupted".to_owned()),
                        !state.queue.is_empty(),
                    )
                }
            }
        };

        if let Some(msg) = log_msg {
            emit_log(&inner, LogLevel::Debug, msg);
        }
        if let Some(ev) = event_to_emit {
            emit_event(&inner, ev);
        }
        if should_pump {
            pump(&inner);
        }
    });
}

fn run_job(db: &mut ClipboardDb, job: DbJob) -> rusqlite::Result<Vec<ClipboardEntry>> {
    match job {
        DbJob::Load => db.list_all(),
        DbJob::RecordCopy {
            content,
            now_ms,
            max_unpinned,
        } => {
            db.record_copy(&content, now_ms, max_unpinned)?;
            db.list_all()
        }
        DbJob::Prune { max_unpinned } => {
            db.prune_unpinned(max_unpinned)?;
            db.list_all()
        }
        DbJob::SetPinned { id, pinned } => {
            db.set_pinned(id, pinned)?;
            db.list_all()
        }
        DbJob::Delete(id) => {
            db.delete_entry(id)?;
            db.list_all()
        }
        DbJob::ClearUnpinned => {
            db.clear_unpinned()?;
            db.list_all()
        }
    }
}

fn emit_event(inner: &Rc<RefCell<ServiceInner>>, event: ClipboardEvent) {
    let cb = Rc::clone(&inner.borrow().on_event);
    cb(event);
}

fn emit_log(inner: &Rc<RefCell<ServiceInner>>, level: LogLevel, msg: String) {
    let cb = Rc::clone(&inner.borrow().on_log);
    cb(level, msg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn unique_temp_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!(
                "nusa-clip-svc-{label}-{}-{nanos}",
                std::process::id()
            ))
            .join("clipboard.db")
    }

    fn run_on_main_context(f: impl FnOnce(glib::MainLoop) + 'static) {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| {
            let main_loop = glib::MainLoop::new(Some(&ctx), false);
            let loop_timeout = main_loop.clone();
            ctx.spawn_local(async move {
                glib::timeout_future(Duration::from_secs(5)).await;
                loop_timeout.quit();
            });
            f(main_loop.clone());
            main_loop.run();
        })
        .expect("thread-default MainContext");
    }

    #[test]
    fn sequential_jobs_persist_and_sync_entries() {
        let db_path = unique_temp_path("crud");
        let events: Rc<RefCell<Vec<ClipboardEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));

        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);
        let path_cleanup = db_path.clone();

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(ClipboardService::new(
                db_path,
                Rc::new(move |ev| {
                    ev_cb.borrow_mut().push(ev);
                }),
                Rc::new(move |lvl, msg| {
                    log_cb.borrow_mut().push((lvl, msg));
                }),
            ));

            svc.enqueue(DbJob::Load);
            svc.enqueue(DbJob::RecordCopy {
                content: "first".into(),
                now_ms: 10,
                max_unpinned: 10,
            });
            svc.enqueue(DbJob::RecordCopy {
                content: "second".into(),
                now_ms: 20,
                max_unpinned: 10,
            });

            let svc_c = Rc::clone(&svc);
            let ev_check = Rc::clone(&ev_ref);
            let ml = main_loop.clone();
            glib::MainContext::ref_thread_default().spawn_local(async move {
                // Đợi 3 job đầu hoàn tất.
                for _ in 0..100 {
                    if ev_check.borrow().len() >= 3 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                let id_second = match ev_check.borrow().last() {
                    Some(ClipboardEvent::DbSynced(rows)) => rows[0].id,
                    other => panic!("unexpected event: {other:?}"),
                };
                svc_c.enqueue(DbJob::SetPinned {
                    id: id_second,
                    pinned: true,
                });
                svc_c.enqueue(DbJob::RecordCopy {
                    content: "third".into(),
                    now_ms: 30,
                    max_unpinned: 10,
                });
                svc_c.enqueue(DbJob::Prune { max_unpinned: 1 });
                svc_c.enqueue(DbJob::ClearUnpinned);
                svc_c.enqueue(DbJob::Delete(id_second));

                for _ in 0..100 {
                    if ev_check.borrow().len() >= 8 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 8, "events: {evs:?}");
        assert!(matches!(evs[0], ClipboardEvent::Loaded(ref v) if v.is_empty()));
        assert!(matches!(evs[2], ClipboardEvent::DbSynced(ref v) if v.len() == 2));
        assert!(matches!(evs[6], ClipboardEvent::DbSynced(ref v) if v.len() == 1 && v[0].pinned));
        assert!(matches!(evs[7], ClipboardEvent::DbSynced(ref v) if v.is_empty()));
        assert!(logs.borrow().is_empty());

        if let Some(parent) = path_cleanup.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn db_open_failure_degrades_gracefully_without_retrying() {
        // Dùng một file thường làm thư mục cha để ClipboardDb::open thất bại chắc chắn.
        let blocking_file = unique_temp_path("blocked").with_file_name("blocker");
        if let Some(parent) = blocking_file.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&blocking_file, b"not-a-dir").unwrap();
        let bad_db_path = blocking_file.join("clipboard.db");

        let events: Rc<RefCell<Vec<ClipboardEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));

        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);
        let cleanup_dir = blocking_file.parent().unwrap().to_path_buf();

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(ClipboardService::new(
                bad_db_path,
                Rc::new(move |ev| ev_cb.borrow_mut().push(ev)),
                Rc::new(move |lvl, msg| log_cb.borrow_mut().push((lvl, msg))),
            ));

            svc.enqueue(DbJob::Load);
            let svc_c = Rc::clone(&svc);
            let ev_check = Rc::clone(&ev_ref);
            let ml = main_loop.clone();
            glib::MainContext::ref_thread_default().spawn_local(async move {
                for _ in 0..100 {
                    if !ev_check.borrow().is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                // Enqueue thêm sau khi đã db_unavailable -> không lặp lại open() hay log thêm.
                svc_c.enqueue(DbJob::RecordCopy {
                    content: "ignored".into(),
                    now_ms: 10,
                    max_unpinned: 10,
                });
                svc_c.enqueue(DbJob::Load);
                glib::timeout_future(Duration::from_millis(20)).await;
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 2);
        assert!(matches!(evs[0], ClipboardEvent::Loaded(ref v) if v.is_empty()));
        assert!(matches!(evs[1], ClipboardEvent::Loaded(ref v) if v.is_empty()));

        let logs = logs.borrow();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].0, LogLevel::Debug);
        assert!(!logs[0].1.to_ascii_lowercase().contains("error"));
        assert!(!logs[0].1.to_ascii_lowercase().contains("failed"));

        let _ = fs::remove_dir_all(cleanup_dir);
    }
}
