//! Dịch vụ nền cho feature `tray` (Mốc 6b): tuần tự hoá mọi tác vụ SQLite và kiểm tra
//! tệp cục bộ qua `gio::spawn_blocking` trên `glib::MainContext::ref_thread_default()`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::{gio, glib};

use super::db::{ResolvedFile, TrayDb, TrayItem, resolve_local_file};
use super::state::TrayEvent;
use crate::protocol::LogLevel;

/// Các công việc SQLite được xếp hàng chạy tuần tự ngoài main thread.
#[derive(Debug, Clone)]
pub enum DbJob {
    Load,
    AddUris {
        uris: Vec<String>,
        now_ms: i64,
        max_items: usize,
    },
    Prune {
        max_items: usize,
    },
    Delete(i64),
    Clear,
}

impl DbJob {
    fn is_load(&self) -> bool {
        matches!(self, DbJob::Load)
    }
}

enum JobOutcome {
    Items(Vec<TrayItem>),
    OpenUnavailable,
    IoIssue,
}

struct ServiceInner {
    db_path: PathBuf,
    db: Option<TrayDb>,
    db_unavailable: bool,
    open_logged: bool,
    queue: VecDeque<DbJob>,
    in_flight: bool,
    cancelled: bool,
    on_event: Rc<dyn Fn(TrayEvent)>,
    on_log: Rc<dyn Fn(LogLevel, String)>,
}

/// Hàng đợi tuần tự cho các thao tác SQLite của feature `tray`.
pub struct TrayService {
    inner: Rc<RefCell<ServiceInner>>,
}

impl TrayService {
    pub fn new(
        db_path: PathBuf,
        on_event: Rc<dyn Fn(TrayEvent)>,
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
            emit_event(&self.inner, TrayEvent::Loaded(Vec::new()));
            return;
        }
        pump(&self.inner);
    }
}

impl Drop for TrayService {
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
                match TrayDb::open(&db_path) {
                    Ok(opened) => db_opt = Some(opened),
                    Err(_) => return (None, JobOutcome::OpenUnavailable),
                }
            }
            let Some(ref mut db) = db_opt else {
                return (None, JobOutcome::OpenUnavailable);
            };
            let res = run_job(db, job);
            let outcome = match res {
                Ok(items) => JobOutcome::Items(items),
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
                Ok((returned_db, JobOutcome::Items(items))) => {
                    state.db = returned_db;
                    let ev = if is_load {
                        TrayEvent::Loaded(items)
                    } else {
                        TrayEvent::DbSynced(items)
                    };
                    (Some(ev), None, !state.queue.is_empty())
                }
                Ok((_, JobOutcome::OpenUnavailable)) => {
                    state.db = None;
                    state.db_unavailable = true;
                    state.queue.clear();
                    let msg = if !state.open_logged {
                        state.open_logged = true;
                        Some("tray db unavailable, keeping empty state".to_owned())
                    } else {
                        None
                    };
                    (Some(TrayEvent::Loaded(Vec::new())), msg, false)
                }
                Ok((returned_db, JobOutcome::IoIssue)) => {
                    state.db = returned_db;
                    let ev = is_load.then(|| TrayEvent::Loaded(Vec::new()));
                    (
                        ev,
                        Some("tray db operation skipped".to_owned()),
                        !state.queue.is_empty(),
                    )
                }
                Err(_) => {
                    let ev = is_load.then(|| TrayEvent::Loaded(Vec::new()));
                    (
                        ev,
                        Some("tray worker task interrupted".to_owned()),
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

fn run_job(db: &mut TrayDb, job: DbJob) -> rusqlite::Result<Vec<TrayItem>> {
    match job {
        DbJob::Load => {
            let rows = db.list_all()?;
            let mut stale_ids = Vec::new();
            let mut valid = Vec::with_capacity(rows.len());
            for row in rows {
                if resolve_local_file(&row.uri).is_some() {
                    valid.push(row);
                } else {
                    stale_ids.push(row.id);
                }
            }
            if !stale_ids.is_empty() {
                db.delete_ids(&stale_ids)?;
            }
            Ok(valid)
        }
        DbJob::AddUris {
            uris,
            now_ms,
            max_items,
        } => {
            let resolved: Vec<ResolvedFile> =
                uris.iter().filter_map(|u| resolve_local_file(u)).collect();
            if !resolved.is_empty() {
                db.upsert_items(&resolved, now_ms, max_items)?;
            }
            db.list_all()
        }
        DbJob::Prune { max_items } => {
            db.prune(max_items)?;
            db.list_all()
        }
        DbJob::Delete(id) => {
            db.delete_item(id)?;
            db.list_all()
        }
        DbJob::Clear => {
            db.clear()?;
            db.list_all()
        }
    }
}

fn emit_event(inner: &Rc<RefCell<ServiceInner>>, event: TrayEvent) {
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
    use gtk::gio::prelude::FileExt;
    use std::fs;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "nusa-tray-svc-{label}-{}-{nanos}",
            std::process::id()
        ))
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
    fn sequential_jobs_resolve_prune_delete_and_drop_stale_on_load() {
        let dir = unique_temp_dir("crud");
        fs::create_dir_all(&dir).unwrap();
        let file1 = dir.join("doc1.txt");
        let file2 = dir.join("doc2.txt");
        let file3 = dir.join("stale.txt");
        fs::write(&file1, b"1").unwrap();
        fs::write(&file2, b"2").unwrap();
        fs::write(&file3, b"3").unwrap();

        let uri1 = gio::File::for_path(&file1).uri().to_string();
        let uri2 = gio::File::for_path(&file2).uri().to_string();
        let uri3 = gio::File::for_path(&file3).uri().to_string();
        let missing = format!("{uri1}-does-not-exist");

        let db_path = dir.join("tray.db");
        let events: Rc<RefCell<Vec<TrayEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));

        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);
        let db_path_c = db_path.clone();

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(TrayService::new(
                db_path_c,
                Rc::new(move |ev| ev_cb.borrow_mut().push(ev)),
                Rc::new(move |lvl, msg| log_cb.borrow_mut().push((lvl, msg))),
            ));

            svc.enqueue(DbJob::Load);
            svc.enqueue(DbJob::AddUris {
                uris: vec![uri1, uri2, uri3, missing],
                now_ms: 100,
                max_items: 10,
            });

            let svc_c = Rc::clone(&svc);
            let ev_check = Rc::clone(&ev_ref);
            let ml = main_loop.clone();
            glib::MainContext::ref_thread_default().spawn_local(async move {
                for _ in 0..100 {
                    if ev_check.borrow().len() >= 2 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                let first_id = match ev_check.borrow().last() {
                    Some(TrayEvent::DbSynced(rows)) => {
                        assert_eq!(rows.len(), 3);
                        rows[2].id
                    }
                    other => panic!("unexpected event: {other:?}"),
                };
                svc_c.enqueue(DbJob::Delete(first_id));
                svc_c.enqueue(DbJob::Prune { max_items: 1 });
                svc_c.enqueue(DbJob::Clear);

                for _ in 0..100 {
                    if ev_check.borrow().len() >= 5 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 5, "events: {evs:?}");
        assert!(matches!(evs[0], TrayEvent::Loaded(ref v) if v.is_empty()));
        assert!(matches!(evs[1], TrayEvent::DbSynced(ref v) if v.len() == 3));
        assert!(matches!(evs[2], TrayEvent::DbSynced(ref v) if v.len() == 2));
        assert!(matches!(evs[3], TrayEvent::DbSynced(ref v) if v.len() == 1));
        assert!(matches!(evs[4], TrayEvent::DbSynced(ref v) if v.is_empty()));
        assert!(logs.borrow().is_empty());

        // Tạo lại DB có 1 mục còn tồn tại + 1 mục đã bị xoá file -> Load phải lọc bỏ mục mất file.
        {
            let mut raw = TrayDb::open(&db_path).unwrap();
            raw.upsert_items(
                &[
                    resolve_local_file(&gio::File::for_path(&file2).uri()).unwrap(),
                    ResolvedFile {
                        uri: gio::File::for_path(&file3).uri().to_string(),
                        display_name: "stale.txt".into(),
                        mime_type: "text/plain".into(),
                    },
                ],
                500,
                10,
            )
            .unwrap();
        }
        let _ = fs::remove_file(&file3);

        let reload_events: Rc<RefCell<Vec<TrayEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let reload_ref = Rc::clone(&reload_events);
        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&reload_ref);
            let svc = Rc::new(TrayService::new(
                db_path,
                Rc::new(move |ev| ev_cb.borrow_mut().push(ev)),
                Rc::new(|_, _| {}),
            ));
            svc.enqueue(DbJob::Load);
            let ev_check = Rc::clone(&reload_ref);
            let ml = main_loop.clone();
            glib::MainContext::ref_thread_default().spawn_local(async move {
                let _keep_svc = svc;
                for _ in 0..100 {
                    if !ev_check.borrow().is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });
        });

        let reloaded = reload_events.borrow();
        assert_eq!(reloaded.len(), 1);
        match &reloaded[0] {
            TrayEvent::Loaded(rows) => {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].display_name, "doc2.txt");
            }
            other => panic!("unexpected reload: {other:?}"),
        }

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn db_open_failure_degrades_gracefully_without_retrying() {
        let dir = unique_temp_dir("blocked");
        fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocker");
        fs::write(&blocker, b"not-a-dir").unwrap();
        let bad_db_path = blocker.join("tray.db");

        let events: Rc<RefCell<Vec<TrayEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(TrayService::new(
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
                svc_c.enqueue(DbJob::Clear);
                svc_c.enqueue(DbJob::Load);
                glib::timeout_future(Duration::from_millis(20)).await;
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 2);
        assert!(matches!(evs[0], TrayEvent::Loaded(ref v) if v.is_empty()));
        assert!(matches!(evs[1], TrayEvent::Loaded(ref v) if v.is_empty()));

        let logs = logs.borrow();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].0, LogLevel::Debug);
        assert!(!logs[0].1.to_ascii_lowercase().contains("error"));
        assert!(!logs[0].1.to_ascii_lowercase().contains("failed"));

        let _ = fs::remove_dir_all(dir);
    }
}
