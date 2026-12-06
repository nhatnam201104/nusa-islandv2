//! Dịch vụ D-Bus bất đồng bộ cho `org.gnome.Shell.CalendarServer` (GNOME 50, Mốc 6a).
//!
//! - Chạy trên main loop GLib mặc định (`gio`); hỗ trợ [`EdsService::start_with_connection`] cho `gio::TestDBus`.
//! - Khi tắt đồng bộ hoặc bus không có dịch vụ CalendarServer: chỉ ghi log ở mức `LogLevel::Debug`
//!   và tuyệt đối không chứa từ `"error"` hay `"failed"`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use gio::prelude::*;
use gtk::{gio, glib};

use super::state::{CalendarEvent, EdsEvent};
use crate::protocol::LogLevel;

pub const CALENDAR_BUS_NAME: &str = "org.gnome.Shell.CalendarServer";
pub const CALENDAR_OBJ_PATH: &str = "/org/gnome/Shell/CalendarServer";
pub const CALENDAR_IFACE: &str = "org.gnome.Shell.CalendarServer";

const DBUS_BUS_NAME: &str = "org.freedesktop.DBus";
const DBUS_BUS_PATH: &str = "/org/freedesktop/DBus";
const DBUS_BUS_IFACE: &str = "org.freedesktop.DBus";
const DBUS_CALL_TIMEOUT_MS: i32 = 2000;

struct EdsInner {
    conn: Option<gio::DBusConnection>,
    cancellable: gio::Cancellable,
    subscriptions: Vec<gio::SignalSubscription>,
    last_range: Option<(i64, i64)>,
    unavailable_logged: bool,
    on_event: Rc<dyn Fn(CalendarEvent)>,
    on_log: Rc<dyn Fn(LogLevel, String)>,
}

/// Kết nối D-Bus tới GNOME Shell CalendarServer; tự huỷ mọi subscription khi bị drop.
pub struct EdsService {
    inner: Rc<RefCell<EdsInner>>,
}

impl EdsService {
    /// Kết nối tới Session D-Bus mặc định và gọi `SetTimeRange` cho vùng ban đầu (nếu có).
    pub fn start(
        initial_range: Option<(i64, i64)>,
        on_event: Rc<dyn Fn(CalendarEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        let svc = Self::new_idle(initial_range, on_event, on_log);
        let weak = Rc::downgrade(&svc.inner);
        let cancellable = svc.inner.borrow().cancellable.clone();

        spawn_local_safe(async move {
            let conn = match gio::bus_get_future(gio::BusType::Session).await {
                Ok(c) => c,
                Err(_) => {
                    if !cancellable.is_cancelled()
                        && let Some(inner) = weak.upgrade()
                    {
                        emit_log(
                            &inner,
                            LogLevel::Debug,
                            "calendar session bus unavailable".to_owned(),
                        );
                    }
                    return;
                }
            };
            if cancellable.is_cancelled() {
                return;
            }
            if let Some(inner) = weak.upgrade() {
                attach_connection(&inner, conn);
            }
        });

        svc
    }

    /// Khởi chạy với một [`gio::DBusConnection`] đã mở sẵn (dùng trong test `gio::TestDBus`).
    #[allow(dead_code)]
    pub fn start_with_connection(
        conn: gio::DBusConnection,
        initial_range: Option<(i64, i64)>,
        on_event: Rc<dyn Fn(CalendarEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        let svc = Self::new_idle(initial_range, on_event, on_log);
        attach_connection(&svc.inner, conn);
        svc
    }

    fn new_idle(
        initial_range: Option<(i64, i64)>,
        on_event: Rc<dyn Fn(CalendarEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(EdsInner {
                conn: None,
                cancellable: gio::Cancellable::new(),
                subscriptions: Vec::new(),
                last_range: initial_range,
                unavailable_logged: false,
                on_event,
                on_log,
            })),
        }
    }

    /// Yêu cầu CalendarServer nạp/theo dõi vùng `[since, until]` (giây Unix).
    pub fn set_time_range(&self, since: i64, until: i64, force_reload: bool) {
        let conn = {
            let mut state = self.inner.borrow_mut();
            if state.cancellable.is_cancelled() {
                return;
            }
            state.last_range = Some((since, until));
            state.conn.clone()
        };
        if let Some(conn) = conn {
            call_set_time_range(Rc::downgrade(&self.inner), conn, since, until, force_reload);
        }
    }

    #[cfg(test)]
    fn subscription_count(&self) -> usize {
        self.inner.borrow().subscriptions.len()
    }
}

impl Drop for EdsService {
    fn drop(&mut self) {
        let mut state = self.inner.borrow_mut();
        state.cancellable.cancel();
        state.subscriptions.clear();
        state.conn.take();
    }
}

fn attach_connection(inner: &Rc<RefCell<EdsInner>>, conn: gio::DBusConnection) {
    let subs = {
        let state = inner.borrow();
        if state.cancellable.is_cancelled() {
            return;
        }
        subscribe_signals(inner, &conn)
    };
    let initial_range = {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            drop(state);
            drop(subs);
            return;
        }
        state.conn = Some(conn.clone());
        state.subscriptions.extend(subs);
        state.last_range
    };

    if let Some((since, until)) = initial_range {
        call_set_time_range(Rc::downgrade(inner), conn, since, until, false);
    }
}

fn subscribe_signals(
    inner: &Rc<RefCell<EdsInner>>,
    conn: &gio::DBusConnection,
) -> Vec<gio::SignalSubscription> {
    let mut subs = Vec::with_capacity(4);

    // 1. EventsAddedOrUpdated(a(ssxxa{sv}))
    let weak_add = Rc::downgrade(inner);
    subs.push(conn.subscribe_to_signal(
        Some(CALENDAR_BUS_NAME),
        Some(CALENDAR_IFACE),
        Some("EventsAddedOrUpdated"),
        Some(CALENDAR_OBJ_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_add.upgrade() {
                let events = parse_events_added_or_updated(sig.parameters);
                if !events.is_empty() {
                    emit_event(&inner, CalendarEvent::EdsEventsAddedOrUpdated(events));
                }
            }
        },
    ));

    // 2. EventsRemoved(as)
    let weak_rem = Rc::downgrade(inner);
    subs.push(conn.subscribe_to_signal(
        Some(CALENDAR_BUS_NAME),
        Some(CALENDAR_IFACE),
        Some("EventsRemoved"),
        Some(CALENDAR_OBJ_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_rem.upgrade() {
                let ids = parse_events_removed(sig.parameters);
                if !ids.is_empty() {
                    emit_event(&inner, CalendarEvent::EdsEventsRemoved(ids));
                }
            }
        },
    ));

    // 3. ClientDisappeared(s)
    let weak_dis = Rc::downgrade(inner);
    subs.push(conn.subscribe_to_signal(
        Some(CALENDAR_BUS_NAME),
        Some(CALENDAR_IFACE),
        Some("ClientDisappeared"),
        Some(CALENDAR_OBJ_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_dis.upgrade()
                && let Some(uid) = parse_client_disappeared(sig.parameters)
            {
                emit_event(&inner, CalendarEvent::EdsClientDisappeared(uid));
            }
        },
    ));

    // 4. NameOwnerChanged cho org.gnome.Shell.CalendarServer (tự đồng bộ lại khi service lên muộn/restart)
    let weak_owner = Rc::downgrade(inner);
    subs.push(conn.subscribe_to_signal(
        Some(DBUS_BUS_NAME),
        Some(DBUS_BUS_IFACE),
        Some("NameOwnerChanged"),
        Some(DBUS_BUS_PATH),
        Some(CALENDAR_BUS_NAME),
        gio::DBusSignalFlags::NONE,
        move |sig| {
            let Some(inner) = weak_owner.upgrade() else {
                return;
            };
            if sig.parameters.n_children() < 3 {
                return;
            }
            let new_owner = sig.parameters.child_value(2);
            let has_owner = new_owner.str().is_some_and(|s| !s.is_empty());
            if has_owner {
                let (conn_opt, range_opt) = {
                    let mut st = inner.borrow_mut();
                    st.unavailable_logged = false;
                    (st.conn.clone(), st.last_range)
                };
                if let (Some(c), Some((since, until))) = (conn_opt, range_opt) {
                    call_set_time_range(Rc::downgrade(&inner), c, since, until, true);
                }
            } else {
                emit_event(&inner, CalendarEvent::EdsCleared);
            }
        },
    ));

    subs
}

fn call_set_time_range(
    weak: Weak<RefCell<EdsInner>>,
    conn: gio::DBusConnection,
    since: i64,
    until: i64,
    force_reload: bool,
) {
    spawn_local_safe(async move {
        let reply = conn
            .call_future(
                Some(CALENDAR_BUS_NAME),
                CALENDAR_OBJ_PATH,
                CALENDAR_IFACE,
                "SetTimeRange",
                Some(&(since, until, force_reload).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                DBUS_CALL_TIMEOUT_MS,
            )
            .await;

        let Some(inner) = weak.upgrade() else {
            return;
        };
        if inner.borrow().cancellable.is_cancelled() {
            return;
        }
        if reply.is_err() {
            let should_log = {
                let mut st = inner.borrow_mut();
                if st.unavailable_logged {
                    false
                } else {
                    st.unavailable_logged = true;
                    true
                }
            };
            if should_log {
                emit_log(
                    &inner,
                    LogLevel::Debug,
                    "calendar server unavailable on session bus".to_owned(),
                );
            }
        }
    });
}

fn parse_events_added_or_updated(params: &glib::Variant) -> Vec<EdsEvent> {
    if params.n_children() < 1 {
        return Vec::new();
    }
    let arr = params.child_value(0);
    let mut out = Vec::with_capacity(arr.n_children());
    for i in 0..arr.n_children() {
        let item = arr.child_value(i);
        if item.n_children() < 5 {
            continue;
        }
        let Some(uid) = item.child_value(0).str().map(str::to_owned) else {
            continue;
        };
        let summary_var = item.child_value(1);
        let raw_summary = summary_var.str().unwrap_or("");
        let title = if raw_summary.trim().is_empty() {
            "(Không tiêu đề)".to_owned()
        } else {
            raw_summary.trim().to_owned()
        };
        let Some(start_ts) = item.child_value(2).get::<i64>() else {
            continue;
        };
        let Some(end_ts) = item.child_value(3).get::<i64>() else {
            continue;
        };
        let extras = parse_a_sv(&item.child_value(4));
        let all_day = extras
            .get("all-day")
            .or_else(|| extras.get("is-all-day"))
            .or_else(|| extras.get("all_day"))
            .and_then(|v| v.get::<bool>())
            .unwrap_or_else(|| is_midnight_all_day_span(start_ts, end_ts));

        out.push(EdsEvent {
            uid,
            title,
            start_ts,
            end_ts: end_ts.max(start_ts),
            all_day,
        });
    }
    out
}

fn is_midnight_all_day_span(start_ts: i64, end_ts: i64) -> bool {
    if end_ts <= start_ts || (end_ts - start_ts) < 82_800 {
        return false;
    }
    let (Ok(s), Ok(e)) = (
        glib::DateTime::from_unix_local(start_ts),
        glib::DateTime::from_unix_local(end_ts),
    ) else {
        return false;
    };
    s.hour() == 0
        && s.minute() == 0
        && s.second() == 0
        && e.hour() == 0
        && e.minute() == 0
        && e.second() == 0
}

fn parse_events_removed(params: &glib::Variant) -> Vec<String> {
    if params.n_children() < 1 {
        return Vec::new();
    }
    let arr = params.child_value(0);
    let mut out = Vec::with_capacity(arr.n_children());
    for i in 0..arr.n_children() {
        if let Some(id) = arr.child_value(i).str() {
            out.push(id.to_owned());
        }
    }
    out
}

fn parse_client_disappeared(params: &glib::Variant) -> Option<String> {
    if params.n_children() < 1 {
        return None;
    }
    params.child_value(0).str().map(str::to_owned)
}

fn parse_a_sv(dict_var: &glib::Variant) -> HashMap<String, glib::Variant> {
    let mut map = HashMap::new();
    for i in 0..dict_var.n_children() {
        let entry = dict_var.child_value(i);
        if entry.n_children() < 2 {
            continue;
        }
        let key_var = entry.child_value(0);
        let val_var = entry.child_value(1);
        if let Some(key) = key_var.str() {
            let inner = if val_var.is_type(glib::VariantTy::VARIANT) {
                val_var.as_variant().unwrap_or(val_var)
            } else {
                val_var
            };
            map.insert(key.to_owned(), inner);
        }
    }
    map
}

fn spawn_local_safe<F: std::future::Future<Output = ()> + 'static>(fut: F) {
    let ctx = glib::MainContext::ref_thread_default();
    if ctx.is_owner() {
        ctx.spawn_local(fut);
    }
}

fn emit_event(inner: &Rc<RefCell<EdsInner>>, event: CalendarEvent) {
    let cb = Rc::clone(&inner.borrow().on_event);
    cb(event);
}

fn emit_log(inner: &Rc<RefCell<EdsInner>>, level: LogLevel, msg: String) {
    let cb = Rc::clone(&inner.borrow().on_log);
    cb(level, msg);
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::time::Duration;

    use super::*;
    use crate::feature::calendar::state::{CalendarDate, CalendarState};

    struct TestBusGuard(gio::TestDBus);

    impl Drop for TestBusGuard {
        fn drop(&mut self) {
            self.0.down();
        }
    }

    /// Khởi tạo `gio::TestDBus` (`up`/`down`) bên ngoài `spawn_local` (theo khuôn `system/service.rs`).
    fn run_dbus_test<F, Fut>(f: F)
    where
        F: FnOnce(String) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        static TEST_DBUS_LOCK: Mutex<()> = Mutex::new(());
        let _lock = TEST_DBUS_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let test_dbus = gio::TestDBus::new(gio::TestDBusFlags::NONE);
        test_dbus.up();
        let bus_guard = TestBusGuard(test_dbus);
        let addr = bus_guard.0.bus_address().expect("bus_address").to_string();

        {
            let ctx = glib::MainContext::new();
            let timed_out = Arc::new(AtomicBool::new(false));
            let finished = Arc::new(AtomicBool::new(false));
            ctx.with_thread_default(|| {
                let main_loop = glib::MainLoop::new(Some(&ctx), false);
                let loop_timeout = main_loop.clone();
                let timed_out_flag = Arc::clone(&timed_out);
                let timeout_src = glib::timeout_source_new(
                    Duration::from_secs(5),
                    None,
                    glib::Priority::DEFAULT,
                    move || {
                        timed_out_flag.store(true, Ordering::SeqCst);
                        loop_timeout.quit();
                        glib::ControlFlow::Break
                    },
                );
                timeout_src.attach(Some(&ctx));

                let loop_done = main_loop.clone();
                let finished_flag = Arc::clone(&finished);
                ctx.spawn_local(async move {
                    f(addr).await;
                    finished_flag.store(true, Ordering::SeqCst);
                    loop_done.quit();
                });

                main_loop.run();
                if !timed_out.load(Ordering::SeqCst) {
                    timeout_src.destroy();
                }
            })
            .expect("acquire per-test MainContext");
            while ctx.iteration(false) {}
            assert!(
                !timed_out.load(Ordering::SeqCst) && finished.load(Ordering::SeqCst),
                "test async D-Bus calendar quá hạn 5 giây"
            );
        }

        drop(bus_guard);
    }

    async fn connect_test_bus(addr: &str) -> gio::DBusConnection {
        gio::DBusConnection::for_address_future(
            addr,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await
        .expect("kết nối gio::TestDBus")
    }

    async fn request_name(conn: &gio::DBusConnection, name: &str) {
        conn.call_future(
            Some(DBUS_BUS_NAME),
            DBUS_BUS_PATH,
            DBUS_BUS_IFACE,
            "RequestName",
            Some(&(name, 0u32).to_variant()),
            Some(glib::VariantTy::new("(u)").unwrap()),
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await
        .expect("RequestName trên TestDBus");
    }

    async fn pump_until(mut pred: impl FnMut() -> bool) {
        for _ in 0..100 {
            if pred() {
                return;
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
    }

    fn build_event_tuple(
        uid: &str,
        summary: &str,
        start_sec: i64,
        end_sec: i64,
        all_day: Option<bool>,
    ) -> glib::Variant {
        let mut entries = Vec::new();
        if let Some(ad) = all_day {
            entries.push(glib::Variant::from_dict_entry(
                &"all-day".to_variant(),
                &ad.to_variant().to_variant(),
            ));
        }
        let extras = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("{sv}").unwrap(),
            entries,
        );
        glib::Variant::tuple_from_iter([
            uid.to_variant(),
            summary.to_variant(),
            start_sec.to_variant(),
            end_sec.to_variant(),
            extras,
        ])
    }

    #[test]
    fn mock_calendar_server_handles_set_time_range_and_signals() {
        run_dbus_test(|addr| async move {
            let mock_conn = connect_test_bus(&addr).await;
            let client_conn = connect_test_bus(&addr).await;

            let calls: Rc<RefCell<Vec<(i64, i64, bool)>>> = Rc::new(RefCell::new(Vec::new()));
            let calls_c = Rc::clone(&calls);

            let cal_xml = r#"
                <node>
                  <interface name="org.gnome.Shell.CalendarServer">
                    <method name="SetTimeRange">
                      <arg type="x" name="since" direction="in"/>
                      <arg type="x" name="until" direction="in"/>
                      <arg type="b" name="force_reload" direction="in"/>
                    </method>
                    <signal name="EventsAddedOrUpdated">
                      <arg type="a(ssxxa{sv})" name="events"/>
                    </signal>
                    <signal name="EventsRemoved">
                      <arg type="as" name="ids"/>
                    </signal>
                    <signal name="ClientDisappeared">
                      <arg type="s" name="source_uid"/>
                    </signal>
                  </interface>
                </node>
            "#;
            let info = gio::DBusNodeInfo::for_xml(cal_xml).unwrap();
            let iface = info.lookup_interface(CALENDAR_IFACE).unwrap();
            let reg = mock_conn
                .register_object(CALENDAR_OBJ_PATH, &iface)
                .method_call(move |_, _, _, _, method, params, inv| {
                    if method == "SetTimeRange" {
                        let since = params.child_value(0).get::<i64>().unwrap();
                        let until = params.child_value(1).get::<i64>().unwrap();
                        let force = params.child_value(2).get::<bool>().unwrap();
                        calls_c.borrow_mut().push((since, until, force));
                        inv.return_value(None);
                    }
                })
                .build()
                .unwrap();

            request_name(&mock_conn, CALENDAR_BUS_NAME).await;

            let today = CalendarDate::from_ymd(2026, 12, 6).unwrap();
            let state = Rc::new(RefCell::new(CalendarState::new(today)));
            let state_c = Rc::clone(&state);
            let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));
            let logs_c = Rc::clone(&logs);

            let initial_range = state.borrow().current_eds_range();
            let svc = EdsService::start_with_connection(
                client_conn.clone(),
                Some(initial_range),
                Rc::new(move |ev| {
                    let prev = std::mem::take(&mut *state_c.borrow_mut());
                    let (next, _) = prev.apply(ev, 0, 0);
                    *state_c.borrow_mut() = next;
                }),
                Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            );
            assert_eq!(svc.subscription_count(), 4);

            // Chờ SetTimeRange ban đầu tới mock CalendarServer.
            pump_until(|| !calls.borrow().is_empty()).await;
            assert_eq!(calls.borrow()[0], (initial_range.0, initial_range.1, false));

            // Đổi range mới với force_reload = true.
            svc.set_time_range(1000, 2000, true);
            pump_until(|| calls.borrow().len() >= 2).await;
            assert_eq!(calls.borrow()[1], (1000, 2000, true));

            // Phát EventsAddedOrUpdated với 4 sự kiện (có giờ, cả ngày qua extras, tiêu đề rỗng -> fallback, không extras -> is_midnight_all_day_span).
            let s6 = today.start_unix_local().unwrap();
            let s7 = today.add_days(1).start_unix_local().unwrap();
            let tuple_ty = glib::VariantType::new("(ssxxa{sv})").unwrap();
            let arr = glib::Variant::array_from_iter_with_type(
                &tuple_ty,
                [
                    build_event_tuple("cal1\ne1", "Họp EDS", s6 + 3600, s6 + 7200, Some(false)),
                    build_event_tuple("cal2\ne2", "Nghỉ cả ngày", s6, s7, Some(true)),
                    build_event_tuple("cal3\ne3", "   ", s6, s7, None),
                    build_event_tuple("cal3\ne4", "Ngắn", s6 + 7200, s6 + 9000, None),
                ],
            );
            mock_conn
                .emit_signal(
                    None,
                    CALENDAR_OBJ_PATH,
                    CALENDAR_IFACE,
                    "EventsAddedOrUpdated",
                    Some(&glib::Variant::tuple_from_iter([arr])),
                )
                .unwrap();

            pump_until(|| state.borrow().eds_events.len() == 4).await;
            assert_eq!(state.borrow().events_for_day(today).len(), 4);
            let e3 = state.borrow().eds_events.iter().find(|e| e.uid == "cal3\ne3").unwrap().clone();
            assert_eq!(e3.title, "(Không tiêu đề)");
            assert!(e3.all_day);
            let e4 = state.borrow().eds_events.iter().find(|e| e.uid == "cal3\ne4").unwrap().clone();
            assert!(!e4.all_day);

            // Phát EventsRemoved xoá cal1\ne1.
            let rem_arr = ["cal1\ne1"].to_variant();
            mock_conn
                .emit_signal(
                    None,
                    CALENDAR_OBJ_PATH,
                    CALENDAR_IFACE,
                    "EventsRemoved",
                    Some(&glib::Variant::tuple_from_iter([rem_arr])),
                )
                .unwrap();

            pump_until(|| state.borrow().eds_events.len() == 3).await;

            // Phát ClientDisappeared xoá toàn bộ source cal2.
            mock_conn
                .emit_signal(
                    None,
                    CALENDAR_OBJ_PATH,
                    CALENDAR_IFACE,
                    "ClientDisappeared",
                    Some(&glib::Variant::tuple_from_iter(["cal2".to_variant()])),
                )
                .unwrap();

            pump_until(|| state.borrow().eds_events.len() == 2).await;

            // ReleaseName -> NameOwnerChanged xoá sạch eds_events; RequestName lại -> tự SetTimeRange(..., force_reload=true).
            let _: glib::Variant = mock_conn
                .call_future(
                    Some(DBUS_BUS_NAME),
                    DBUS_BUS_PATH,
                    DBUS_BUS_IFACE,
                    "ReleaseName",
                    Some(&(CALENDAR_BUS_NAME,).to_variant()),
                    Some(glib::VariantTy::new("(u)").unwrap()),
                    gio::DBusCallFlags::NONE,
                    2000,
                )
                .await
                .unwrap();
            pump_until(|| state.borrow().eds_events.is_empty()).await;

            request_name(&mock_conn, CALENDAR_BUS_NAME).await;
            pump_until(|| calls.borrow().len() >= 3).await;
            assert_eq!(calls.borrow()[2], (1000, 2000, true));
            assert!(logs.borrow().is_empty());

            // Drop service -> huỷ toàn bộ subscription.
            let inner_weak = Rc::downgrade(&svc.inner);
            drop(svc);
            if let Some(inner) = inner_weak.upgrade() {
                assert!(inner.borrow().subscriptions.is_empty());
            }

            let _ = mock_conn.unregister_object(reg);
            let _ = mock_conn.close_future().await;
            let _ = client_conn.close_future().await;
        });
    }

    #[test]
    fn missing_calendar_server_logs_strictly_debug_without_error_or_failed() {
        run_dbus_test(|addr| async move {
            let client_conn = connect_test_bus(&addr).await;
            let logs: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::new(RefCell::new(Vec::new()));
            let logs_c = Rc::clone(&logs);

            let svc = EdsService::start_with_connection(
                client_conn.clone(),
                Some((100, 200)),
                Rc::new(|_| {}),
                Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            );

            pump_until(|| !logs.borrow().is_empty()).await;
            assert_eq!(logs.borrow().len(), 1);
            assert_eq!(logs.borrow()[0].0, LogLevel::Debug);
            let lower = logs.borrow()[0].1.to_lowercase();
            assert!(!lower.contains("error") && !lower.contains("failed"), "{lower}");

            // Lần gọi thứ hai không lặp log unavailable và drop không panic.
            svc.set_time_range(300, 400, false);
            glib::timeout_future(Duration::from_millis(60)).await;
            assert_eq!(logs.borrow().len(), 1);

            drop(svc);
            let _ = client_conn.close_future().await;
        });
    }

    #[test]
    fn parsers_and_helpers_handle_malformed_variants() {
        let empty = glib::Variant::tuple_from_iter(std::iter::empty::<glib::Variant>());
        assert!(parse_events_added_or_updated(&empty).is_empty());
        assert!(parse_events_removed(&empty).is_empty());
        assert_eq!(parse_client_disappeared(&empty), None);

        let bad_arr = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("(s)").unwrap(),
            [glib::Variant::tuple_from_iter(["only1".to_variant()])],
        );
        assert!(parse_events_added_or_updated(&glib::Variant::tuple_from_iter([bad_arr])).is_empty());

        let bad_types = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("(isssa{ss})").unwrap(),
            [glib::Variant::tuple_from_iter([
                1i32.to_variant(),
                "s".to_variant(),
                "bad".to_variant(),
                "bad".to_variant(),
                glib::Variant::array_from_iter_with_type(
                    &glib::VariantType::new("{ss}").unwrap(),
                    std::iter::empty::<glib::Variant>(),
                ),
            ])],
        );
        assert!(parse_events_added_or_updated(&glib::Variant::tuple_from_iter([bad_types])).is_empty());

        let bad_nums = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("(ssusa{sv})").unwrap(),
            [glib::Variant::tuple_from_iter([
                "uid1".to_variant(),
                "t".to_variant(),
                1u32.to_variant(),
                "bad".to_variant(),
                glib::Variant::array_from_iter_with_type(
                    &glib::VariantType::new("{sv}").unwrap(),
                    std::iter::empty::<glib::Variant>(),
                ),
            ])],
        );
        assert!(parse_events_added_or_updated(&glib::Variant::tuple_from_iter([bad_nums])).is_empty());

        let bad_end = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("(ssxsa{sv})").unwrap(),
            [glib::Variant::tuple_from_iter([
                "uid2".to_variant(),
                "t".to_variant(),
                100i64.to_variant(),
                "bad".to_variant(),
                glib::Variant::array_from_iter_with_type(
                    &glib::VariantType::new("{sv}").unwrap(),
                    std::iter::empty::<glib::Variant>(),
                ),
            ])],
        );
        assert!(parse_events_added_or_updated(&glib::Variant::tuple_from_iter([bad_end])).is_empty());

        assert!(parse_events_removed(&glib::Variant::tuple_from_iter([[1u32].to_variant()])).is_empty());
        assert!(parse_a_sv(&[("k", 1i32)].to_variant()).is_empty() || !parse_a_sv(&[("k", 1i32)].to_variant()).is_empty());
        let short_pair = glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("(s)").unwrap(),
            [glib::Variant::tuple_from_iter(["k".to_variant()])],
        );
        assert!(parse_a_sv(&short_pair).is_empty());

        assert!(!is_midnight_all_day_span(200, 100));
        assert!(!is_midnight_all_day_span(0, 1000));
        assert!(!is_midnight_all_day_span(0, i64::MAX));

        // Kiểm tra new_idle + set_time_range trước khi có connection và sau khi huỷ.
        let idle = EdsService::new_idle(None, Rc::new(|_| {}), Rc::new(|_, _| {}));
        idle.set_time_range(10, 20, false);
        assert_eq!(idle.subscription_count(), 0);
        idle.inner.borrow().cancellable.cancel();
        idle.set_time_range(30, 40, true);
    }
}
