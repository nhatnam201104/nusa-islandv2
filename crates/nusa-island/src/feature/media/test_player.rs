//! Player MPRIS2 giả trên `gio::TestDBus` phục vụ unit test `service.rs` (Mốc 2, T5).
//!
//! Kết nối tới bus riêng qua `DBusConnection::for_address_future` (không dùng bus phiên thật),
//! đồng thời tuần tự hoá việc tạo/huỷ `gio::TestDBus` qua `Mutex` để `g_setenv` nội bộ của GLib
//! không tranh chấp giữa các thread `cargo test`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};

use super::service::attach_timeout_local_once;

static TEST_DBUS_LOCK: Mutex<()> = Mutex::new(());

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

const INTROSPECTION_XML: &str = r#"
<node>
  <interface name='org.freedesktop.DBus.Properties'>
    <method name='Get'>
      <arg type='s' name='interface_name' direction='in'/>
      <arg type='s' name='property_name' direction='in'/>
      <arg type='v' name='value' direction='out'/>
    </method>
    <method name='GetAll'>
      <arg type='s' name='interface_name' direction='in'/>
      <arg type='a{sv}' name='properties' direction='out'/>
    </method>
    <method name='Set'>
      <arg type='s' name='interface_name' direction='in'/>
      <arg type='s' name='property_name' direction='in'/>
      <arg type='v' name='value' direction='in'/>
    </method>
    <signal name='PropertiesChanged'>
      <arg type='s' name='interface_name'/>
      <arg type='a{sv}' name='changed_properties'/>
      <arg type='as' name='invalidated_properties'/>
    </signal>
  </interface>
  <interface name='org.mpris.MediaPlayer2.Player'>
    <method name='Play'/>
    <method name='Pause'/>
    <method name='PlayPause'/>
    <method name='Next'/>
    <method name='Previous'/>
    <method name='Seek'>
      <arg type='x' name='Offset' direction='in'/>
    </method>
    <method name='SetPosition'>
      <arg type='o' name='TrackId' direction='in'/>
      <arg type='x' name='Position' direction='in'/>
    </method>
    <signal name='Seeked'>
      <arg type='x' name='Position'/>
    </signal>
  </interface>
</node>
"#;

pub(super) struct TestBusHarness {
    dbus: gio::TestDBus,
    address: String,
}

impl TestBusHarness {
    pub(super) fn lock() -> MutexGuard<'static, ()> {
        TEST_DBUS_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn start() -> Self {
        let dbus = gio::TestDBus::new(gio::TestDBusFlags::NONE);
        dbus.up();
        let address = dbus
            .bus_address()
            .expect("TestDBus phải cấp bus address")
            .to_string();
        Self { dbus, address }
    }

    pub(super) fn address(&self) -> &str {
        &self.address
    }

    pub(super) async fn connect_to(address: &str) -> gio::DBusConnection {
        gio::DBusConnection::for_address_future(
            address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await
        .expect("kết nối TestDBus thành công")
    }
}

pub(super) async fn wait_until<F: Fn() -> bool>(timeout: Duration, cond: F) {
    let deadline = std::time::Instant::now() + timeout;
    while !cond() {
        assert!(
            std::time::Instant::now() < deadline,
            "hết thời gian chờ điều kiện trong TestDBus"
        );
        sleep_ms(15).await;
    }
}

impl Drop for TestBusHarness {
    fn drop(&mut self) {
        self.dbus.down();
    }
}

struct FakeState {
    status: String,
    title: String,
    artist: String,
    position_us: i64,
    calls: Vec<String>,
    pending_hung: Vec<gio::DBusMethodInvocation>,
}

pub(super) struct FakeMprisPlayer {
    conn: gio::DBusConnection,
    bus_name: String,
    reg_ids: Vec<gio::RegistrationId>,
    name_id: Option<gio::OwnerId>,
    state: Rc<RefCell<FakeState>>,
}

impl FakeMprisPlayer {
    pub(super) async fn register(
        conn: gio::DBusConnection,
        bus_name: &str,
        status: &str,
        title: &str,
        artist: &str,
    ) -> Self {
        Self::register_inner(conn, bus_name, status, title, artist, false).await
    }

    pub(super) async fn register_unresponsive(conn: gio::DBusConnection, bus_name: &str) -> Self {
        Self::register_inner(conn, bus_name, "Playing", "Hung", "Artist", true).await
    }

    async fn register_inner(
        conn: gio::DBusConnection,
        bus_name: &str,
        status: &str,
        title: &str,
        artist: &str,
        unresponsive: bool,
    ) -> Self {
        let state = Rc::new(RefCell::new(FakeState {
            status: status.to_owned(),
            title: title.to_owned(),
            artist: artist.to_owned(),
            position_us: 10_000_000,
            calls: Vec::new(),
            pending_hung: Vec::new(),
        }));

        let node = gio::DBusNodeInfo::for_xml(INTROSPECTION_XML).unwrap();
        let props_iface = node.lookup_interface(PROPS_IFACE).unwrap();
        let player_iface = node.lookup_interface(PLAYER_IFACE).unwrap();

        let state_props = Rc::clone(&state);
        let props_reg = conn
            .register_object(MPRIS_PATH, &props_iface)
            .method_call(move |_conn, _sender, _path, _iface, method, params, inv| {
                if unresponsive {
                    state_props.borrow_mut().pending_hung.push(inv);
                    return;
                }
                match method {
                    "GetAll" => {
                        let map = build_props_map(&state_props.borrow());
                        inv.return_value(Some(&(map,).to_variant()));
                    }
                    "Get" => {
                        let prop = params.child_value(1).get::<String>().unwrap_or_default();
                        if prop == "Position" {
                            let pos = state_props.borrow().position_us;
                            inv.return_value(Some(&(pos.to_variant(),).to_variant()));
                        } else {
                            inv.return_value(Some(&(false.to_variant(),).to_variant()));
                        }
                    }
                    "Set" => {
                        inv.return_value(None);
                    }
                    _ => inv.return_error(gio::DBusError::UnknownMethod, "unknown"),
                }
            })
            .build()
            .expect("đăng ký Properties interface");

        let state_player = Rc::clone(&state);
        let player_reg = conn
            .register_object(MPRIS_PATH, &player_iface)
            .method_call(move |_conn, _sender, _path, _iface, method, params, inv| {
                if unresponsive {
                    state_player.borrow_mut().pending_hung.push(inv);
                    return;
                }
                let record = match method {
                    "SetPosition" => {
                        let tid = params
                            .child_value(0)
                            .get::<glib::variant::ObjectPath>()
                            .map(|p| p.as_str().to_owned())
                            .unwrap_or_default();
                        let pos = params.child_value(1).get::<i64>().unwrap_or(0);
                        format!("SetPosition({tid},{pos})")
                    }
                    "Seek" => {
                        let off = params.child_value(0).get::<i64>().unwrap_or(0);
                        format!("Seek({off})")
                    }
                    other => other.to_owned(),
                };
                state_player.borrow_mut().calls.push(record);
                inv.return_value(None);
            })
            .build()
            .expect("đăng ký Player interface");

        let acquired = Rc::new(RefCell::new(false));
        let acquired_cb = Rc::clone(&acquired);
        let name_id = gio::bus_own_name_on_connection(
            &conn,
            bus_name,
            gio::BusNameOwnerFlags::NONE,
            move |_, _| {
                *acquired_cb.borrow_mut() = true;
            },
            |_, _| {},
        );

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !*acquired.borrow() {
            assert!(
                std::time::Instant::now() < deadline,
                "không lấy được tên bus {bus_name}"
            );
            sleep_ms(10).await;
        }

        Self {
            conn,
            bus_name: bus_name.to_owned(),
            reg_ids: vec![props_reg, player_reg],
            name_id: Some(name_id),
            state,
        }
    }

    pub(super) fn set_title(&self, title: &str) {
        self.state.borrow_mut().title = title.to_owned();
        let meta = build_metadata_map(&self.state.borrow());
        let mut changed: HashMap<String, glib::Variant> = HashMap::new();
        changed.insert("Metadata".into(), meta.to_variant());
        let invalidated: Vec<String> = Vec::new();
        let _ = self.conn.emit_signal(
            None,
            MPRIS_PATH,
            PROPS_IFACE,
            "PropertiesChanged",
            Some(&(PLAYER_IFACE, changed, invalidated).to_variant()),
        );
    }

    pub(super) fn emit_seeked(&self, position_us: i64) {
        self.state.borrow_mut().position_us = position_us;
        let _ = self.conn.emit_signal(
            None,
            MPRIS_PATH,
            PLAYER_IFACE,
            "Seeked",
            Some(&(position_us,).to_variant()),
        );
    }

    pub(super) fn calls(&self) -> Vec<String> {
        self.state.borrow().calls.clone()
    }

    pub(super) async fn unregister(mut self) {
        self.state.borrow_mut().pending_hung.clear();
        if let Some(id) = self.name_id.take() {
            gio::bus_unown_name(id);
        }
        for reg in self.reg_ids.drain(..) {
            let _ = self.conn.unregister_object(reg);
        }
        let _ = &self.bus_name;
        sleep_ms(25).await;
    }
}

impl Drop for FakeMprisPlayer {
    fn drop(&mut self) {
        if let Some(id) = self.name_id.take() {
            gio::bus_unown_name(id);
        }
        for reg in self.reg_ids.drain(..) {
            let _ = self.conn.unregister_object(reg);
        }
    }
}

fn build_metadata_map(st: &FakeState) -> HashMap<String, glib::Variant> {
    let mut meta: HashMap<String, glib::Variant> = HashMap::new();
    let tid = glib::variant::ObjectPath::try_from("/org/mpris/MediaPlayer2/Track/1").unwrap();
    meta.insert("mpris:trackid".into(), tid.to_variant());
    meta.insert("xesam:title".into(), st.title.clone().to_variant());
    meta.insert("xesam:artist".into(), vec![st.artist.clone()].to_variant());
    meta.insert("xesam:album".into(), "Test Album".to_variant());
    meta.insert("mpris:length".into(), (180_000_000_i64).to_variant());
    meta
}

fn build_props_map(st: &FakeState) -> HashMap<String, glib::Variant> {
    let mut map: HashMap<String, glib::Variant> = HashMap::new();
    map.insert("PlaybackStatus".into(), st.status.clone().to_variant());
    map.insert("Metadata".into(), build_metadata_map(st).to_variant());
    map.insert("Position".into(), st.position_us.to_variant());
    map.insert("Rate".into(), 1.0_f64.to_variant());
    map.insert("CanPlay".into(), true.to_variant());
    map.insert("CanPause".into(), true.to_variant());
    map.insert("CanGoNext".into(), true.to_variant());
    map.insert("CanGoPrevious".into(), true.to_variant());
    map.insert("CanSeek".into(), true.to_variant());
    map.insert("Shuffle".into(), false.to_variant());
    map
}

fn sleep_ms(ms: u64) -> impl Future<Output = ()> {
    struct SleepSlot {
        done: AtomicBool,
        waker: Mutex<Option<Waker>>,
    }
    struct SleepFuture(Arc<SleepSlot>);
    impl Future for SleepFuture {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if self.0.done.load(Ordering::Acquire) {
                Poll::Ready(())
            } else {
                *self.0.waker.lock().unwrap() = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    let slot = Arc::new(SleepSlot {
        done: AtomicBool::new(false),
        waker: Mutex::new(None),
    });
    let slot_cb = Arc::clone(&slot);
    let _ = attach_timeout_local_once(Duration::from_millis(ms), move || {
        slot_cb.done.store(true, Ordering::Release);
        if let Some(w) = slot_cb.waker.lock().unwrap().take() {
            w.wake();
        }
    });
    SleepFuture(slot)
}
