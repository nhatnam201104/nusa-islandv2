//! Hàng đợi tuần tự cho các thao tác SQLite của feature `calendar` qua `gio::spawn_blocking`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::{gio, glib};

use super::db::{CalendarDb, LocalEvent};
use super::state::CalendarEvent;
use crate::protocol::LogLevel;

/// Các tác vụ SQLite xếp hàng chạy tuần tự ngoài main thread.
#[derive(Debug, Clone)]
pub enum DbJob {
    Load,
    Insert {
        title: String,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
        created_at_ms: i64,
    },
    Delete(i64),
}

impl DbJob {
    fn is_load(&self) -> bool {
        matches!(self, DbJob::Load)
    }
}

enum JobOutcome {
    Events(Vec<LocalEvent>),
    OpenUnavailable,
    IoIssue,
}

struct ServiceInner {
    db_path: PathBuf,
    db: Option<CalendarDb>,
    db_unavailable: bool,
    open_logged: bool,
    queue: VecDeque<DbJob>,
    in_flight: bool,
    cancelled: bool,
    on_event: Rc<dyn Fn(CalendarEvent)>,
    on_log: Rc<dyn Fn(LogLevel, String)>,
}

/// Hàng đợi tuần tự các thao tác SQLite cho `calendar`.
pub struct CalendarDbService {
    inner: Rc<RefCell<ServiceInner>>,
}

impl CalendarDbService {
    pub fn new(
        db_path: PathBuf,
        on_event: Rc<dyn Fn(CalendarEvent)>,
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
            emit_event(&self.inner, CalendarEvent::LocalLoaded(Vec::new()));
            return;
        }
        pump(&self.inner);
    }
}

impl Drop for CalendarDbService {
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
                match CalendarDb::open(&db_path) {
                    Ok(opened) => db_opt = Some(opened),
                    Err(_) => return (None, JobOutcome::OpenUnavailable),
                }
            }
            let Some(ref mut db) = db_opt else {
                return (None, JobOutcome::OpenUnavailable);
            };
            let outcome = match run_job(db, job) {
                Ok(events) => JobOutcome::Events(events),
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
                Ok((returned_db, JobOutcome::Events(events))) => {
                    state.db = returned_db;
                    let ev = if is_load {
                        CalendarEvent::LocalLoaded(events)
                    } else {
                        CalendarEvent::LocalDbSynced(events)
                    };
                    (Some(ev), None, !state.queue.is_empty())
                }
                Ok((_, JobOutcome::OpenUnavailable)) => {
                    state.db = None;
                    state.db_unavailable = true;
                    state.queue.clear();
                    let msg = if !state.open_logged {
                        state.open_logged = true;
                        Some("calendar db unavailable, keeping empty local events".to_owned())
                    } else {
                        None
                    };
                    (Some(CalendarEvent::LocalLoaded(Vec::new())), msg, false)
                }
                Ok((returned_db, JobOutcome::IoIssue)) => {
                    state.db = returned_db;
                    let ev = is_load.then(|| CalendarEvent::LocalLoaded(Vec::new()));
                    (
                        ev,
                        Some("calendar db operation skipped".to_owned()),
                        !state.queue.is_empty(),
                    )
                }
                Err(_) => {
                    let ev = is_load.then(|| CalendarEvent::LocalLoaded(Vec::new()));
                    (
                        ev,
                        Some("calendar worker task interrupted".to_owned()),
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

fn run_job(db: &mut CalendarDb, job: DbJob) -> rusqlite::Result<Vec<LocalEvent>> {
    match job {
        DbJob::Load => db.list_all(),
        DbJob::Insert {
            title,
            start_ts,
            end_ts,
            all_day,
            created_at_ms,
        } => {
            db.insert_event(&title, start_ts, end_ts, all_day, created_at_ms)?;
            db.list_all()
        }
        DbJob::Delete(id) => {
            db.delete_event(id)?;
            db.list_all()
        }
    }
}

fn emit_event(inner: &Rc<RefCell<ServiceInner>>, event: CalendarEvent) {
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
            .join(format!("nusa-cal-svc-{label}-{}-{nanos}", std::process::id()))
            .join("calendar.db")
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
    fn sequential_jobs_insert_load_and_delete() {
        let db_path = unique_temp_path("crud");
        let events: Rc<RefCell<Vec<CalendarEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));

        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);
        let path_cleanup = db_path.clone();

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(CalendarDbService::new(
                db_path,
                Rc::new(move |ev| ev_cb.borrow_mut().push(ev)),
                Rc::new(move |lvl, msg| log_cb.borrow_mut().push((lvl, msg))),
            ));

            svc.enqueue(DbJob::Load);
            svc.enqueue(DbJob::Insert {
                title: "Họp sáng".into(),
                start_ts: 1000,
                end_ts: 2000,
                all_day: false,
                created_at_ms: 10,
            });
            svc.enqueue(DbJob::Insert {
                title: "Nghỉ lễ".into(),
                start_ts: 500,
                end_ts: 900,
                all_day: true,
                created_at_ms: 20,
            });

            let svc_c = Rc::clone(&svc);
            let ev_check = Rc::clone(&ev_ref);
            let ml = main_loop.clone();
            glib::MainContext::ref_thread_default().spawn_local(async move {
                for _ in 0..100 {
                    if ev_check.borrow().len() >= 3 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                let first_id = match ev_check.borrow().last() {
                    Some(CalendarEvent::LocalDbSynced(rows)) => rows[0].id,
                    other => panic!("unexpected event: {other:?}"),
                };
                svc_c.enqueue(DbJob::Delete(first_id));
                for _ in 0..100 {
                    if ev_check.borrow().len() >= 4 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 4, "events: {evs:?}");
        assert!(matches!(evs[0], CalendarEvent::LocalLoaded(ref v) if v.is_empty()));
        assert!(matches!(evs[2], CalendarEvent::LocalDbSynced(ref v) if v.len() == 2));
        assert!(matches!(evs[3], CalendarEvent::LocalDbSynced(ref v) if v.len() == 1));
        assert!(logs.borrow().is_empty());

        if let Some(parent) = path_cleanup.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn db_open_failure_degrades_gracefully_without_error_or_failed() {
        let blocking_file = unique_temp_path("blocked").with_file_name("blocker");
        if let Some(parent) = blocking_file.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&blocking_file, b"not-a-dir").unwrap();
        let bad_db_path = blocking_file.join("calendar.db");

        let events: Rc<RefCell<Vec<CalendarEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let ev_ref = Rc::clone(&events);
        let log_ref = Rc::clone(&logs);
        let cleanup_dir = blocking_file.parent().unwrap().to_path_buf();

        run_on_main_context(move |main_loop| {
            let ev_cb = Rc::clone(&ev_ref);
            let log_cb = Rc::clone(&log_ref);
            let svc = Rc::new(CalendarDbService::new(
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
                svc_c.enqueue(DbJob::Load);
                glib::timeout_future(Duration::from_millis(20)).await;
                ml.quit();
            });
        });

        let evs = events.borrow();
        assert_eq!(evs.len(), 2);
        assert!(matches!(evs[0], CalendarEvent::LocalLoaded(ref v) if v.is_empty()));

        let logs = logs.borrow();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].0, LogLevel::Debug);
        assert!(!logs[0].1.to_ascii_lowercase().contains("error"));
        assert!(!logs[0].1.to_ascii_lowercase().contains("failed"));

        let _ = fs::remove_dir_all(cleanup_dir);
    }
}
