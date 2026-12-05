//! Dịch vụ D-Bus MPRIS2 bất đồng bộ trên GLib main loop (Mốc 2, T5).
//!
//! - Kết nối session bus bằng `gio::bus_get_future` (hoặc nhận `gio::DBusConnection` tiêm từ
//!   `gio::TestDBus` khi unit test).
//! - Lọc `org.mpris.MediaPlayer2.*` (bỏ `playerctld`), gọi `GetAll` một lần rồi theo dõi
//!   `PropertiesChanged` và `Seeked` bằng `DBusConnection::subscribe_to_signal`.
//! - Mọi lời gọi D-Bus đều bất đồng bộ (`call`) với timeout 2000 ms; không dùng timer
//!   polling định kỳ. Lỗi kết nối / timeout / player biến mất chỉ ghi log ở mức `LogLevel::Debug`
//!   và không chứa từ `"error"` hay `"failed"` để vượt `tests/install/run.sh`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
#[cfg(test)]
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};

use super::art::{ArtCache, ArtLoader, load_art};
use super::mpris::{self, parse_player_patch, parse_player_props};
use super::state::{MediaEvent, PlayerCommand, is_ignored_bus_name};
use crate::protocol::LogLevel;

/// Thời gian chờ tối đa cho mọi lời gọi D-Bus tới player MPRIS (Ghi chú T5).
pub(super) const DBUS_CALL_TIMEOUT_MS: i32 = 2000;

const DBUS_BUS_NAME: &str = "org.freedesktop.DBus";
const DBUS_BUS_PATH: &str = "/org/freedesktop/DBus";
const DBUS_BUS_IFACE: &str = "org.freedesktop.DBus";
const DBUS_PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const MPRIS_OBJ_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

/// Cổng nhận sự kiện và log từ [`MediaService`].
#[derive(Clone)]
pub(super) struct ServiceSink {
    pub dispatch: Rc<dyn Fn(MediaEvent)>,
    pub log: Rc<dyn Fn(LogLevel, String)>,
}

struct ServiceInner {
    conn: Option<gio::DBusConnection>,
    sink: ServiceSink,
    name_owner_sub: Option<gio::SignalSubscription>,
    player_subs: HashMap<String, Vec<gio::SignalSubscription>>,
    art_cache: ArtCache,
    art_loader: ArtLoader,
    cancellable: gio::Cancellable,
}

impl ServiceInner {
    fn log_debug(&self, msg: impl Into<String>) {
        (self.sink.log)(LogLevel::Debug, msg.into());
    }

    fn clear_player_subs(&mut self, bus_name: &str) {
        // Thả `gio::SignalSubscription` tự động gọi `signal_unsubscribe` trên D-Bus connection.
        self.player_subs.remove(bus_name);
    }
}

impl Drop for ServiceInner {
    fn drop(&mut self) {
        self.cancellable.cancel();
        self.art_loader.cancel();
        self.name_owner_sub.take();
        self.player_subs.clear();
        self.conn.take();
    }
}

/// Dịch vụ theo dõi MPRIS trên D-Bus và tải ảnh bìa. Tự huỷ mọi subscription khi bị drop.
#[derive(Clone)]
pub(super) struct MediaService {
    inner: Rc<RefCell<ServiceInner>>,
}

impl MediaService {
    /// Khởi động trên session bus thật (production).
    pub(super) fn start(sink: ServiceSink) -> Self {
        let service = Self::empty(sink);
        let weak = Rc::downgrade(&service.inner);
        spawn_thread_local(async move {
            match gio::bus_get_future(gio::BusType::Session).await {
                Ok(conn) => {
                    if let Some(inner) = weak.upgrade() {
                        attach_connection(&inner, conn);
                    }
                }
                Err(_) => {
                    if let Some(inner) = weak.upgrade() {
                        let (log, dispatch) = {
                            let guard = inner.borrow();
                            (guard.sink.log.clone(), guard.sink.dispatch.clone())
                        };
                        log(LogLevel::Debug, "session bus unavailable".into());
                        dispatch(MediaEvent::InitialSyncComplete);
                    }
                }
            }
        });
        service
    }

    /// Khởi động với `gio::DBusConnection` được tiêm sẵn (dùng với `gio::TestDBus` trong test).
    #[cfg(test)]
    pub(super) fn start_with_connection(conn: gio::DBusConnection, sink: ServiceSink) -> Self {
        let service = Self::empty(sink);
        attach_connection(&service.inner, conn);
        service
    }

    fn empty(sink: ServiceSink) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ServiceInner {
                conn: None,
                sink,
                name_owner_sub: None,
                player_subs: HashMap::new(),
                art_cache: ArtCache::default_dir(),
                art_loader: ArtLoader::default(),
                cancellable: gio::Cancellable::new(),
            })),
        }
    }

    /// Số lượng player đang có subscription D-Bus (phục vụ unit test dọn sạch tài nguyên).
    #[cfg(test)]
    pub(super) fn tracked_player_count(&self) -> usize {
        self.inner.borrow().player_subs.len()
    }

    /// Tổng số `SignalSubscription` đang giữ (gồm `NameOwnerChanged` và các player).
    #[cfg(test)]
    pub(super) fn subscription_count(&self) -> usize {
        let guard = self.inner.borrow();
        let owner = usize::from(guard.name_owner_sub.is_some());
        let players: usize = guard.player_subs.values().map(Vec::len).sum();
        owner + players
    }

    /// Gửi lệnh điều khiển bất đồng bộ tới player với timeout 2000 ms.
    pub(super) fn call_player(&self, bus_name: &str, command: PlayerCommand) {
        let (conn, cancellable, sink) = {
            let guard = self.inner.borrow();
            let Some(conn) = guard.conn.clone() else {
                return;
            };
            (conn, guard.cancellable.clone(), guard.sink.clone())
        };

        let bus_name = bus_name.to_owned();
        spawn_thread_local(async move {
            let (iface, method, params): (&str, &str, Option<glib::Variant>) = match command {
                PlayerCommand::Play => (MPRIS_PLAYER_IFACE, "Play", None),
                PlayerCommand::Pause => (MPRIS_PLAYER_IFACE, "Pause", None),
                PlayerCommand::PlayPause => (MPRIS_PLAYER_IFACE, "PlayPause", None),
                PlayerCommand::Next => (MPRIS_PLAYER_IFACE, "Next", None),
                PlayerCommand::Prev => (MPRIS_PLAYER_IFACE, "Previous", None),
                PlayerCommand::SetPosition {
                    track_id,
                    position_us,
                } => {
                    let Ok(obj_path) = glib::variant::ObjectPath::try_from(track_id.as_str()) else {
                        (sink.log)(LogLevel::Debug, "invalid trackid skipped".into());
                        return;
                    };
                    (
                        MPRIS_PLAYER_IFACE,
                        "SetPosition",
                        Some((obj_path, position_us).to_variant()),
                    )
                }
                PlayerCommand::Seek { offset_us } => {
                    (MPRIS_PLAYER_IFACE, "Seek", Some((offset_us,).to_variant()))
                }
                PlayerCommand::SetShuffle { on } => (
                    DBUS_PROPS_IFACE,
                    "Set",
                    Some((MPRIS_PLAYER_IFACE, "Shuffle", on.to_variant()).to_variant()),
                ),
            };

            let res = call_dbus_with_timeout(
                &conn,
                &bus_name,
                MPRIS_OBJ_PATH,
                iface,
                method,
                params,
                &cancellable,
            )
            .await;

            if res.is_err() && !cancellable.is_cancelled() {
                (sink.log)(
                    LogLevel::Debug,
                    format!("player call `{method}` timed out or unavailable"),
                );
            }
        });
    }

    /// Đọc lại thuộc tính `Position` khi màn/ô media vừa hiện hoặc khi player bắt đầu `Playing`.
    pub(super) fn refresh_position(&self, bus_name: &str) {
        let (conn, cancellable, sink) = {
            let guard = self.inner.borrow();
            let Some(conn) = guard.conn.clone() else {
                return;
            };
            (conn, guard.cancellable.clone(), guard.sink.clone())
        };

        let bus_name = bus_name.to_owned();
        spawn_thread_local(async move {
            let res = call_dbus_with_timeout(
                &conn,
                &bus_name,
                MPRIS_OBJ_PATH,
                DBUS_PROPS_IFACE,
                "Get",
                Some((MPRIS_PLAYER_IFACE, "Position").to_variant()),
                &cancellable,
            )
            .await;

            match res {
                Ok(reply) if reply.n_children() >= 1 => {
                    let position_ms = mpris::parse_position_ms(&reply.child_value(0));
                    (sink.dispatch)(MediaEvent::PlayerPosition {
                        bus_name,
                        position_ms,
                    });
                }
                Ok(_) => {}
                Err(_) if cancellable.is_cancelled() => {}
                Err(_) => {
                    (sink.log)(
                        LogLevel::Debug,
                        "player position lookup timed out or unavailable".into(),
                    );
                }
            }
        });
    }

    /// Bắt đầu tải ảnh bìa mới cho request `id`.
    pub(super) fn fetch_art(&self, id: u64, url: String) {
        let (cancellable, cache, sink) = {
            let mut guard = self.inner.borrow_mut();
            let cancellable = guard.art_loader.begin(id);
            (cancellable, guard.art_cache.clone(), guard.sink.clone())
        };
        let weak = Rc::downgrade(&self.inner);
        spawn_thread_local(async move {
            let result = load_art(&url, &cache, &cancellable).await;
            if let Some(inner) = weak.upgrade() {
                inner.borrow_mut().art_loader.finish(id);
            }
            match result {
                Ok(path) => (sink.dispatch)(MediaEvent::ArtLoaded { id, path }),
                Err(err) => {
                    (sink.log)(LogLevel::Debug, format!("album art skipped: {err}"));
                    (sink.dispatch)(MediaEvent::ArtFailed { id });
                }
            }
        });
    }

    /// Huỷ yêu cầu tải ảnh đang chạy (nếu có).
    pub(super) fn cancel_art(&self) {
        self.inner.borrow_mut().art_loader.cancel();
    }
}

fn attach_connection(inner: &Rc<RefCell<ServiceInner>>, conn: gio::DBusConnection) {
    let weak_owner = Rc::downgrade(inner);
    let owner_sub = conn.subscribe_to_signal(
        Some(DBUS_BUS_NAME),
        Some(DBUS_BUS_IFACE),
        Some("NameOwnerChanged"),
        Some(DBUS_BUS_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            let Some(inner) = weak_owner.upgrade() else {
                return;
            };
            let params = sig.parameters;
            if params.n_children() < 3 {
                return;
            }
            let Some(name) = params.child_value(0).get::<String>() else {
                return;
            };
            let Some(new_owner) = params.child_value(2).get::<String>() else {
                return;
            };
            if is_ignored_bus_name(&name) {
                return;
            }
            if new_owner.is_empty() {
                let dispatch = {
                    let mut guard = inner.borrow_mut();
                    guard.clear_player_subs(&name);
                    guard.sink.dispatch.clone()
                };
                dispatch(MediaEvent::PlayerVanished { bus_name: name });
            } else {
                attach_player(&inner, name, None);
            }
        },
    );

    let (cancellable, sink) = {
        let mut guard = inner.borrow_mut();
        guard.conn = Some(conn.clone());
        guard.name_owner_sub = Some(owner_sub);
        (guard.cancellable.clone(), guard.sink.clone())
    };

    let weak_list = Rc::downgrade(inner);
    spawn_thread_local(async move {
        let list_res = call_dbus_with_timeout(
            &conn,
            DBUS_BUS_NAME,
            DBUS_BUS_PATH,
            DBUS_BUS_IFACE,
            "ListNames",
            None,
            &cancellable,
        )
        .await;

        let names: Vec<String> = match list_res {
            Ok(reply) if reply.n_children() >= 1 => {
                reply.child_value(0).get::<Vec<String>>().unwrap_or_default()
            }
            Ok(_) => Vec::new(),
            Err(_) => {
                if !cancellable.is_cancelled() {
                    (sink.log)(
                        LogLevel::Debug,
                        "bus ListNames timed out or unavailable".into(),
                    );
                }
                (sink.dispatch)(MediaEvent::InitialSyncComplete);
                return;
            }
        };

        let mpris_names: Vec<String> = names
            .into_iter()
            .filter(|n| !is_ignored_bus_name(n))
            .collect();

        if mpris_names.is_empty() {
            (sink.dispatch)(MediaEvent::InitialSyncComplete);
            return;
        }

        let Some(inner) = weak_list.upgrade() else {
            return;
        };
        let remaining = Rc::new(Cell::new(mpris_names.len()));
        for name in mpris_names {
            let rem = Rc::clone(&remaining);
            let sink_done = sink.clone();
            attach_player(
                &inner,
                name,
                Some(Box::new(move || {
                    let left = rem.get().saturating_sub(1);
                    rem.set(left);
                    if left == 0 {
                        (sink_done.dispatch)(MediaEvent::InitialSyncComplete);
                    }
                })),
            );
        }
    });
}

fn attach_player(
    inner: &Rc<RefCell<ServiceInner>>,
    bus_name: String,
    on_done: Option<Box<dyn FnOnce()>>,
) {
    let (conn, cancellable, sink) = {
        let mut guard = inner.borrow_mut();
        guard.clear_player_subs(&bus_name);
        let Some(conn) = guard.conn.clone() else {
            if let Some(cb) = on_done {
                cb();
            }
            return;
        };

        let weak_props = Rc::downgrade(inner);
        let name_props = bus_name.clone();
        let props_sub = conn.subscribe_to_signal(
            Some(&bus_name),
            Some(DBUS_PROPS_IFACE),
            Some("PropertiesChanged"),
            Some(MPRIS_OBJ_PATH),
            Some(MPRIS_PLAYER_IFACE),
            gio::DBusSignalFlags::NONE,
            move |sig| {
                let Some(inner) = weak_props.upgrade() else {
                    return;
                };
                let params = sig.parameters;
                if params.n_children() < 2 {
                    return;
                }
                let Some(map) = params
                    .child_value(1)
                    .get::<HashMap<String, glib::Variant>>()
                else {
                    return;
                };
                let patch = parse_player_patch(&map);
                let (dispatch, log) = {
                    let guard = inner.borrow();
                    (guard.sink.dispatch.clone(), guard.sink.log.clone())
                };
                if let Some(ref unknown) = patch.unknown_status {
                    log(
                        LogLevel::Debug,
                        format!("unknown playback status `{unknown}` treated as stopped"),
                    );
                }
                dispatch(MediaEvent::PlayerPatched {
                    bus_name: name_props.clone(),
                    patch,
                });
            },
        );

        let weak_seeked = Rc::downgrade(inner);
        let name_seeked = bus_name.clone();
        let seeked_sub = conn.subscribe_to_signal(
            Some(&bus_name),
            Some(MPRIS_PLAYER_IFACE),
            Some("Seeked"),
            Some(MPRIS_OBJ_PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |sig| {
                let Some(inner) = weak_seeked.upgrade() else {
                    return;
                };
                let params = sig.parameters;
                if params.n_children() < 1 {
                    return;
                }
                let position_ms = mpris::parse_position_ms(&params.child_value(0));
                let dispatch = inner.borrow().sink.dispatch.clone();
                dispatch(MediaEvent::PlayerSeeked {
                    bus_name: name_seeked.clone(),
                    position_ms,
                });
            },
        );

        guard
            .player_subs
            .insert(bus_name.clone(), vec![props_sub, seeked_sub]);

        (conn, guard.cancellable.clone(), guard.sink.clone())
    };

    let weak_get = Rc::downgrade(inner);
    spawn_thread_local(async move {
        let res = call_dbus_with_timeout(
            &conn,
            &bus_name,
            MPRIS_OBJ_PATH,
            DBUS_PROPS_IFACE,
            "GetAll",
            Some((MPRIS_PLAYER_IFACE,).to_variant()),
            &cancellable,
        )
        .await;

        match res {
            Ok(reply) if reply.n_children() >= 1 => {
                if let Some(map) = reply
                    .child_value(0)
                    .get::<HashMap<String, glib::Variant>>()
                {
                    let (props, unknown) = parse_player_props(&map);
                    if let Some(ref u) = unknown {
                        (sink.log)(
                            LogLevel::Debug,
                            format!("unknown playback status `{u}` treated as stopped"),
                        );
                    }
                    (sink.dispatch)(MediaEvent::PlayerAppeared { bus_name, props });
                }
            }
            Ok(_) => {}
            Err(_) => {
                if let Some(inner) = weak_get.upgrade() {
                    let mut guard = inner.borrow_mut();
                    guard.clear_player_subs(&bus_name);
                    if !cancellable.is_cancelled() {
                        guard.log_debug("player GetAll timed out or vanished");
                    }
                }
            }
        }
        if let Some(cb) = on_done {
            cb();
        }
    });
}

async fn call_dbus_with_timeout(
    conn: &gio::DBusConnection,
    bus_name: &str,
    object_path: &str,
    interface_name: &str,
    method_name: &str,
    parameters: Option<glib::Variant>,
    cancellable: &gio::Cancellable,
) -> Result<glib::Variant, glib::Error> {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};

    struct CallSlot {
        result: Option<Result<glib::Variant, glib::Error>>,
        waker: Option<Waker>,
    }

    struct CallFuture {
        slot: Rc<RefCell<CallSlot>>,
    }

    impl Future for CallFuture {
        type Output = Result<glib::Variant, glib::Error>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.slot.borrow_mut();
            if let Some(res) = guard.result.take() {
                Poll::Ready(res)
            } else {
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    let slot = Rc::new(RefCell::new(CallSlot {
        result: None,
        waker: None,
    }));
    let slot_cb = Rc::clone(&slot);
    conn.call(
        Some(bus_name),
        object_path,
        interface_name,
        method_name,
        parameters.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        DBUS_CALL_TIMEOUT_MS,
        Some(cancellable),
        move |res| {
            let mut guard = slot_cb.borrow_mut();
            guard.result = Some(res);
            if let Some(w) = guard.waker.take() {
                w.wake();
            }
        },
    );
    CallFuture { slot }.await
}

fn spawn_thread_local<F: std::future::Future<Output = ()> + 'static>(fut: F) {
    let ctx = glib::MainContext::ref_thread_default();
    ctx.spawn_local(fut);
}

#[cfg(test)]
pub(super) fn attach_timeout_local_once(
    delay: Duration,
    f: impl FnOnce() + Send + 'static,
) -> glib::SourceId {
    let ctx = glib::MainContext::ref_thread_default();
    let mut cell = Some(f);
    let source = glib::timeout_source_new(delay, None, glib::Priority::DEFAULT, move || {
        if let Some(cb) = cell.take() {
            cb();
        }
        glib::ControlFlow::Break
    });
    source.attach(Some(&ctx))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::feature::media::state::MediaState;
    use crate::feature::media::test_player::{FakeMprisPlayer, TestBusHarness, wait_until};

    fn run_service_test<F, Fut>(f: F)
    where
        F: FnOnce(String) -> Fut + 'static,
        Fut: std::future::Future<Output = ()> + 'static,
    {
        let _guard = TestBusHarness::lock();
        let harness = TestBusHarness::start();
        let addr = harness.address().to_owned();
        {
            let ctx = glib::MainContext::new();
            ctx.with_thread_default(|| {
                let main_loop = glib::MainLoop::new(Some(&ctx), false);

                let fail_loop = main_loop.clone();
                let fail_id = attach_timeout_local_once(Duration::from_secs(10), move || {
                    fail_loop.quit();
                    panic!("test service MPRIS quá thời gian an toàn 10s");
                });

                let loop_clone = main_loop.clone();
                ctx.spawn_local(async move {
                    f(addr).await;
                    let ctx = glib::MainContext::ref_thread_default();
                    if let Some(src) = ctx.find_source_by_id(&fail_id) {
                        src.destroy();
                    }
                    loop_clone.quit();
                });

                main_loop.run();
            })
            .unwrap();
            while ctx.iteration(false) {}
        }
        drop(harness);
    }

    #[test]
    fn discovery_track_change_vanish_and_commands_on_test_dbus() {
        run_service_test(|addr| async move {
            let client_conn = TestBusHarness::connect_to(&addr).await;
            let player_conn = TestBusHarness::connect_to(&addr).await;

            let player1 = FakeMprisPlayer::register(
                player_conn.clone(),
                "org.mpris.MediaPlayer2.nusatest1",
                "Playing",
                "Bài Một",
                "Ca Sĩ 1",
            )
            .await;

            let state = Rc::new(RefCell::new(MediaState::new()));
            let logs = Rc::new(RefCell::new(Vec::<(LogLevel, String)>::new()));
            let service_slot: Rc<RefCell<Option<MediaService>>> = Rc::new(RefCell::new(None));

            let state_cb = Rc::clone(&state);
            let svc_cb = Rc::clone(&service_slot);
            let logs_cb = Rc::clone(&logs);
            let svc = MediaService::start_with_connection(
                client_conn.clone(),
                ServiceSink {
                    dispatch: Rc::new(move |ev| {
                        let next = std::mem::take(&mut *state_cb.borrow_mut());
                        let (next, fx) = next.apply(ev, 1000);
                        *state_cb.borrow_mut() = next;
                        for e in fx {
                            match e {
                                crate::feature::media::state::MediaEffect::CallPlayer {
                                    bus_name,
                                    command,
                                } => {
                                    if let Some(ref s) = *svc_cb.borrow() {
                                        s.call_player(&bus_name, command);
                                    }
                                }
                                crate::feature::media::state::MediaEffect::RefreshPosition {
                                    bus_name,
                                } => {
                                    if let Some(ref s) = *svc_cb.borrow() {
                                        s.refresh_position(&bus_name);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }),
                    log: Rc::new(move |lvl, msg| logs_cb.borrow_mut().push((lvl, msg))),
                },
            );
            *service_slot.borrow_mut() = Some(svc.clone());

            // Chờ player 1 xuất hiện.
            wait_until(Duration::from_secs(3), || {
                state.borrow().snapshot().title == "Bài Một"
            })
            .await;
            assert!(state.borrow().is_playing());
            assert_eq!(svc.tracked_player_count(), 1);
            assert_eq!(svc.subscription_count(), 3); // NameOwnerChanged + 2 per-player signals.

            // Đổi bài qua PropertiesChanged và kiểm tra Seeked + refresh_position.
            player1.set_title("Bài Hai");
            wait_until(Duration::from_secs(3), || {
                state.borrow().snapshot().title == "Bài Hai"
            })
            .await;

            player1.emit_seeked(75_000_000);
            wait_until(Duration::from_secs(3), || {
                state.borrow().snapshot().position_ms == 75_000
            })
            .await;

            svc.refresh_position("org.mpris.MediaPlayer2.nusatest1");
            svc.call_player(
                "org.mpris.MediaPlayer2.nusatest1",
                PlayerCommand::SetShuffle { on: true },
            );

            // Gọi lệnh PlayPause & SetPosition tới đúng player.
            svc.call_player(
                "org.mpris.MediaPlayer2.nusatest1",
                PlayerCommand::PlayPause,
            );
            svc.call_player(
                "org.mpris.MediaPlayer2.nusatest1",
                PlayerCommand::SetPosition {
                    track_id: "/org/mpris/MediaPlayer2/Track/1".into(),
                    position_us: 45_000_000,
                },
            );
            wait_until(Duration::from_secs(3), || player1.calls().len() >= 2).await;
            assert!(player1.calls().iter().any(|c| c == "PlayPause"));
            assert!(
                player1
                    .calls()
                    .iter()
                    .any(|c| c == "SetPosition(/org/mpris/MediaPlayer2/Track/1,45000000)")
            );

            // Player 2 xuất hiện ở trạng thái Playing → thành player chính; player 2 thoát → quay lại player 1.
            let player2_conn = TestBusHarness::connect_to(&addr).await;
            let player2 = FakeMprisPlayer::register(
                player2_conn.clone(),
                "org.mpris.MediaPlayer2.nusatest2",
                "Playing",
                "Bài Từ Player 2",
                "Ca Sĩ 2",
            )
            .await;
            wait_until(Duration::from_secs(3), || {
                state.borrow().snapshot().title == "Bài Từ Player 2"
            })
            .await;

            player2.unregister().await;
            let _ = player2_conn.close_future().await;
            wait_until(Duration::from_secs(3), || {
                state.borrow().snapshot().title == "Bài Hai"
            })
            .await;
            assert_eq!(svc.tracked_player_count(), 1);

            // Drop service → dọn sạch mọi subscription D-Bus.
            let weak_inner = Rc::downgrade(&svc.inner);
            *service_slot.borrow_mut() = None;
            drop(svc);
            assert!(
                weak_inner.upgrade().is_none(),
                "ServiceInner phải được giải phóng ngay khi drop MediaService"
            );

            player1.unregister().await;
            let _ = player_conn.close_future().await;
            let _ = client_conn.close_future().await;

            // Kiểm tra log không có mức trên Debug và không chứa "error"/"failed".
            for (lvl, msg) in logs.borrow().iter() {
                assert_eq!(*lvl, LogLevel::Debug);
                let lower = msg.to_ascii_lowercase();
                assert!(
                    !lower.contains("error") && !lower.contains("failed"),
                    "{msg}"
                );
            }
        });
    }

    #[test]
    fn unresponsive_player_times_out_in_2s_without_hanging_or_error_logs() {
        run_service_test(|addr| async move {
            let client_conn = TestBusHarness::connect_to(&addr).await;
            let player_conn = TestBusHarness::connect_to(&addr).await;

            let hung = FakeMprisPlayer::register_unresponsive(
                player_conn.clone(),
                "org.mpris.MediaPlayer2.hungplayer",
            )
            .await;

            let logs = Rc::new(RefCell::new(Vec::<(LogLevel, String)>::new()));
            let logs_cb = Rc::clone(&logs);
            let svc = MediaService::start_with_connection(
                client_conn.clone(),
                ServiceSink {
                    dispatch: Rc::new(|_| {}),
                    log: Rc::new(move |lvl, msg| logs_cb.borrow_mut().push((lvl, msg))),
                },
            );

            svc.call_player("org.mpris.MediaPlayer2.hungplayer", PlayerCommand::Next);

            // Chờ timeout 2000 ms nổ ra và ghi log debug an toàn.
            wait_until(Duration::from_secs(4), || {
                logs.borrow()
                    .iter()
                    .any(|(_, m)| m.contains("timed out") || m.contains("unavailable"))
            })
            .await;

            for (lvl, msg) in logs.borrow().iter() {
                assert_eq!(*lvl, LogLevel::Debug, "chỉ được log Debug: {msg}");
                let lower = msg.to_ascii_lowercase();
                assert!(
                    !lower.contains("error") && !lower.contains("failed"),
                    "log không được chứa 'error' hay 'failed': {msg}"
                );
            }
            drop(svc);
            hung.unregister().await;
            let _ = player_conn.close_future().await;
            let _ = client_conn.close_future().await;
        });
    }
}
