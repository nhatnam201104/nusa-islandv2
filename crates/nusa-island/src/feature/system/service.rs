//! Dịch vụ nền cho feature `system` (Mốc 3): theo dõi D-Bus (`UPower`, `BlueZ`) qua `gio`
//! và quản lý timer `1000 ms` đọc `/proc/stat`, `/proc/meminfo` cho `HomeSlot::Meters`.
//!
//! Toàn bộ tác vụ chạy bất đồng bộ trên main loop GLib; không tạo thread hay runtime thứ hai.
//! Thiếu System Bus, `UPower` hoặc `BlueZ` chỉ ghi log ở mức `LogLevel::Debug` và tuyệt đối
//! không chứa chuỗi `"error"` / `"failed"` để giữ sạch `tests/install/run.sh`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::{gio, glib};
use gio::prelude::*;

use super::meters::{CpuTicks, cpu_percent_since, parse_cpu_stat, parse_meminfo_percent};
use super::state::{BtDevice, SystemEvent};
use crate::protocol::LogLevel;

const UPOWER_BUS: &str = "org.freedesktop.UPower";
const UPOWER_DISPLAY_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const UPOWER_DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_ROOT_PATH: &str = "/";
const BLUEZ_DEVICE_IFACE: &str = "org.bluez.Device1";
const BLUEZ_BATTERY_IFACE: &str = "org.bluez.Battery1";

const DBUS_PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const DBUS_OBJMGR_IFACE: &str = "org.freedesktop.DBus.ObjectManager";

const DBUS_CALL_TIMEOUT_MS: i32 = 2000;
const METERS_INTERVAL_MS: u64 = 1000;

/// Trạng thái tích luỹ của UPower `DisplayDevice` để ghép các `PropertiesChanged` cục bộ.
#[derive(Debug, Clone, Copy, Default)]
struct UpowerCache {
    has_baseline: bool,
    is_present: bool,
    state: u32,
    percentage: f64,
}

impl UpowerCache {
    fn apply_props(&mut self, props: &HashMap<String, glib::Variant>) {
        if let Some(v) = props.get("IsPresent").and_then(variant_as_bool) {
            self.is_present = v;
        }
        if let Some(v) = props.get("State").and_then(variant_as_u32) {
            self.state = v;
        }
        if let Some(v) = props.get("Percentage").and_then(variant_as_f64) {
            self.percentage = v;
        }
    }

    fn to_event(self, is_initial: bool) -> SystemEvent {
        // State 2 = Discharging, State 6 = PendingDischarge theo đặc tả UPower.
        let on_battery = self.is_present && (self.state == 2 || self.state == 6);
        SystemEvent::PowerUpdate {
            is_present: self.is_present,
            on_battery,
            percentage: self.percentage,
            is_initial,
        }
    }
}

/// Dữ liệu thô của một thiết bị Bluetooth theo object path để ghép `Device1` + `Battery1`.
#[derive(Debug, Clone, Default)]
struct BtRawDevice {
    has_device1: bool,
    alias: Option<String>,
    name: Option<String>,
    connected: bool,
    battery: Option<u8>,
}

impl BtRawDevice {
    fn apply_device1(&mut self, props: &HashMap<String, glib::Variant>) {
        self.has_device1 = true;
        if let Some(v) = props.get("Alias").and_then(variant_as_string) {
            self.alias = Some(v);
        }
        if let Some(v) = props.get("Name").and_then(variant_as_string) {
            self.name = Some(v);
        }
        if let Some(v) = props.get("Connected").and_then(variant_as_bool) {
            self.connected = v;
        }
    }

    fn apply_battery1(&mut self, props: &HashMap<String, glib::Variant>) {
        if let Some(v) = props.get("Percentage").and_then(variant_as_u8) {
            self.battery = Some(v);
        }
    }

    fn to_bt_device(&self, path: &str) -> Option<BtDevice> {
        if !self.has_device1 {
            return None;
        }
        let name = self
            .alias
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(self.name.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("Bluetooth")
            .to_owned();
        Some(BtDevice {
            path: path.to_owned(),
            name,
            connected: self.connected,
            battery: self.battery,
        })
    }
}

struct ServiceInner {
    on_event: Rc<dyn Fn(SystemEvent)>,
    on_log: Rc<dyn Fn(LogLevel, String)>,
    cancellable: gio::Cancellable,
    subscriptions: Vec<gio::SignalSubscription>,
    upower: UpowerCache,
    bt_devices: HashMap<String, BtRawDevice>,
    bt_has_baseline: bool,
    visible: bool,
    meters_active: bool,
    meters_timer: Option<glib::JoinHandle<()>>,
    prev_cpu: Option<CpuTicks>,
}

/// Dịch vụ D-Bus (`UPower`, `BlueZ`) và bộ đếm giờ `/proc` cho feature `system`.
pub struct SystemService {
    inner: Rc<RefCell<ServiceInner>>,
}

impl SystemService {
    /// Khởi chạy dịch vụ kết nối vào System D-Bus mặc định (bất đồng bộ trên GLib main loop).
    pub fn start(
        on_event: Rc<dyn Fn(SystemEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        let svc = Self::new_idle(on_event, on_log);
        let weak = Rc::downgrade(&svc.inner);
        let cancellable = svc.inner.borrow().cancellable.clone();

        spawn_local_safe(async move {
            let conn = match gio::bus_get_future(gio::BusType::System).await {
                Ok(c) => c,
                Err(_) => {
                    if !cancellable.is_cancelled()
                        && let Some(inner) = weak.upgrade()
                    {
                        emit_log(&inner, LogLevel::Debug, "system D-Bus unavailable".into());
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

    /// Khởi chạy dịch vụ với một [`gio::DBusConnection`] đã có sẵn (dùng cho `gio::TestDBus`).
    #[allow(dead_code)]
    pub fn start_with_connection(
        conn: gio::DBusConnection,
        on_event: Rc<dyn Fn(SystemEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        let svc = Self::new_idle(on_event, on_log);
        attach_connection(&svc.inner, conn);
        svc
    }

    fn new_idle(
        on_event: Rc<dyn Fn(SystemEvent)>,
        on_log: Rc<dyn Fn(LogLevel, String)>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ServiceInner {
                on_event,
                on_log,
                cancellable: gio::Cancellable::new(),
                subscriptions: Vec::new(),
                upower: UpowerCache::default(),
                bt_devices: HashMap::new(),
                bt_has_baseline: false,
                visible: true,
                meters_active: false,
                meters_timer: None,
                prev_cpu: None,
            })),
        }
    }

    /// Cập nhật trạng thái hiển thị layer notch (`visible`). Ẩn layer sẽ dừng timer `/proc` ngay.
    pub fn set_visible(&self, on: bool) {
        {
            let mut state = self.inner.borrow_mut();
            if state.visible == on {
                return;
            }
            state.visible = on;
        }
        sync_meters_timer(&self.inner);
    }

    /// Cập nhật trạng thái hoạt động của `HomeSlot::Meters`. Chỉ lấy mẫu `/proc` khi `active && visible`.
    pub fn set_meters_active(&self, on: bool) {
        {
            let mut state = self.inner.borrow_mut();
            if state.meters_active == on {
                return;
            }
            state.meters_active = on;
        }
        sync_meters_timer(&self.inner);
    }

    #[cfg(test)]
    fn subscription_count(&self) -> usize {
        self.inner.borrow().subscriptions.len()
    }

    #[cfg(test)]
    fn has_meters_timer(&self) -> bool {
        self.inner.borrow().meters_timer.is_some()
    }
}

impl Drop for SystemService {
    fn drop(&mut self) {
        let mut state = self.inner.borrow_mut();
        state.cancellable.cancel();
        if let Some(handle) = state.meters_timer.take() {
            handle.abort();
        }
        state.prev_cpu = None;
        // Thả các SignalSubscription để tự động huỷ đăng ký tín hiệu trên DBusConnection.
        state.subscriptions.clear();
    }
}

fn attach_connection(inner: &Rc<RefCell<ServiceInner>>, conn: gio::DBusConnection) {
    let subs = {
        let state = inner.borrow();
        if state.cancellable.is_cancelled() {
            return;
        }
        subscribe_signals(inner, &conn)
    };
    {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            drop(state);
            drop(subs);
            return;
        }
        state.subscriptions.extend(subs);
    }

    // Khởi tạo dữ liệu ban đầu cho UPower và BlueZ (bất đồng bộ, không chặn main loop).
    fetch_upower_initial(Rc::downgrade(inner), conn.clone());
    fetch_bluez_initial(Rc::downgrade(inner), conn);
}

fn subscribe_signals(
    inner: &Rc<RefCell<ServiceInner>>,
    conn: &gio::DBusConnection,
) -> Vec<gio::SignalSubscription> {
    let mut ids = Vec::with_capacity(5);

    // 1. UPower DisplayDevice PropertiesChanged
    let weak_upower = Rc::downgrade(inner);
    ids.push(conn.subscribe_to_signal(
        Some(UPOWER_BUS),
        Some(DBUS_PROPS_IFACE),
        Some("PropertiesChanged"),
        Some(UPOWER_DISPLAY_PATH),
        Some(UPOWER_DEVICE_IFACE),
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_upower.upgrade() {
                handle_upower_props_changed(&inner, sig.parameters);
            }
        },
    ));

    // 2. BlueZ ObjectManager InterfacesAdded
    let weak_bt_add = Rc::downgrade(inner);
    ids.push(conn.subscribe_to_signal(
        Some(BLUEZ_BUS),
        Some(DBUS_OBJMGR_IFACE),
        Some("InterfacesAdded"),
        Some(BLUEZ_ROOT_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_bt_add.upgrade() {
                handle_bluez_interfaces_added(&inner, sig.parameters);
            }
        },
    ));

    // 3. BlueZ ObjectManager InterfacesRemoved
    let weak_bt_rem = Rc::downgrade(inner);
    ids.push(conn.subscribe_to_signal(
        Some(BLUEZ_BUS),
        Some(DBUS_OBJMGR_IFACE),
        Some("InterfacesRemoved"),
        Some(BLUEZ_ROOT_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_bt_rem.upgrade() {
                handle_bluez_interfaces_removed(&inner, sig.parameters);
            }
        },
    ));

    // 4. BlueZ Device1 PropertiesChanged (mọi object path)
    let weak_bt_dev = Rc::downgrade(inner);
    ids.push(conn.subscribe_to_signal(
        Some(BLUEZ_BUS),
        Some(DBUS_PROPS_IFACE),
        Some("PropertiesChanged"),
        None,
        Some(BLUEZ_DEVICE_IFACE),
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_bt_dev.upgrade() {
                handle_bluez_props_changed(&inner, sig.object_path, sig.parameters);
            }
        },
    ));

    // 5. BlueZ Battery1 PropertiesChanged (mọi object path)
    let weak_bt_bat = Rc::downgrade(inner);
    ids.push(conn.subscribe_to_signal(
        Some(BLUEZ_BUS),
        Some(DBUS_PROPS_IFACE),
        Some("PropertiesChanged"),
        None,
        Some(BLUEZ_BATTERY_IFACE),
        gio::DBusSignalFlags::NONE,
        move |sig| {
            if let Some(inner) = weak_bt_bat.upgrade() {
                handle_bluez_props_changed(&inner, sig.object_path, sig.parameters);
            }
        },
    ));

    ids
}

fn fetch_upower_initial(weak: Weak<RefCell<ServiceInner>>, conn: gio::DBusConnection) {
    spawn_local_safe(async move {
        let reply = conn
            .call_future(
                Some(UPOWER_BUS),
                UPOWER_DISPLAY_PATH,
                DBUS_PROPS_IFACE,
                "GetAll",
                Some(&(UPOWER_DEVICE_IFACE,).to_variant()),
                Some(glib::VariantTy::new("(a{sv})").expect("valid variant type")),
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
        match reply {
            Ok(variant) => {
                let dict_var = variant.child_value(0);
                let props = parse_a_sv(&dict_var);
                let event = {
                    let mut state = inner.borrow_mut();
                    state.upower.apply_props(&props);
                    state.upower.has_baseline = true;
                    state.upower.to_event(true)
                };
                emit_event(&inner, event);
            }
            Err(_) => {
                emit_log(
                    &inner,
                    LogLevel::Debug,
                    "UPower unavailable on system bus".into(),
                );
            }
        }
    });
}

fn fetch_bluez_initial(weak: Weak<RefCell<ServiceInner>>, conn: gio::DBusConnection) {
    spawn_local_safe(async move {
        let reply = conn
            .call_future(
                Some(BLUEZ_BUS),
                BLUEZ_ROOT_PATH,
                DBUS_OBJMGR_IFACE,
                "GetManagedObjects",
                None,
                Some(glib::VariantTy::new("(a{oa{sa{sv}}})").expect("valid variant type")),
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
        match reply {
            Ok(variant) => {
                let objects_var = variant.child_value(0);
                let event = {
                    let mut state = inner.borrow_mut();
                    state.bt_devices.clear();
                    for i in 0..objects_var.n_children() {
                        let entry = objects_var.child_value(i);
                        let path_var = entry.child_value(0);
                        let ifaces_var = entry.child_value(1);
                        if let Some(path) = path_var.str() {
                            let mut raw = BtRawDevice::default();
                            apply_interfaces_map(&mut raw, &ifaces_var);
                            if raw.has_device1 || raw.battery.is_some() {
                                state.bt_devices.insert(path.to_owned(), raw);
                            }
                        }
                    }
                    state.bt_has_baseline = true;
                    snapshot_bt_event(&state.bt_devices, true)
                };
                emit_event(&inner, event);
            }
            Err(_) => {
                emit_log(
                    &inner,
                    LogLevel::Debug,
                    "BlueZ unavailable on system bus".into(),
                );
            }
        }
    });
}

fn handle_upower_props_changed(inner: &Rc<RefCell<ServiceInner>>, params: &glib::Variant) {
    if params.n_children() < 2 {
        return;
    }
    let iface = params.child_value(0);
    if iface.str() != Some(UPOWER_DEVICE_IFACE) {
        return;
    }
    let props = parse_a_sv(&params.child_value(1));
    if props.is_empty() {
        return;
    }
    let event = {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            return;
        }
        state.upower.apply_props(&props);
        let is_initial = !state.upower.has_baseline;
        state.upower.has_baseline = true;
        state.upower.to_event(is_initial)
    };
    emit_event(inner, event);
}

fn handle_bluez_interfaces_added(inner: &Rc<RefCell<ServiceInner>>, params: &glib::Variant) {
    if params.n_children() < 2 {
        return;
    }
    let path_var = params.child_value(0);
    let Some(path) = path_var.str() else {
        return;
    };
    let ifaces_var = params.child_value(1);
    let event = {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            return;
        }
        let raw = state.bt_devices.entry(path.to_owned()).or_default();
        let changed = apply_interfaces_map(raw, &ifaces_var);
        if !changed {
            return;
        }
        let is_initial = !state.bt_has_baseline;
        snapshot_bt_event(&state.bt_devices, is_initial)
    };
    emit_event(inner, event);
}

fn handle_bluez_interfaces_removed(inner: &Rc<RefCell<ServiceInner>>, params: &glib::Variant) {
    if params.n_children() < 2 {
        return;
    }
    let path_var = params.child_value(0);
    let Some(path) = path_var.str() else {
        return;
    };
    let ifaces_var = params.child_value(1);
    let event = {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            return;
        }
        let mut changed = false;
        let mut remove_entry = false;
        if let Some(raw) = state.bt_devices.get_mut(path) {
            for i in 0..ifaces_var.n_children() {
                let item = ifaces_var.child_value(i);
                match item.str() {
                    Some(BLUEZ_DEVICE_IFACE) => {
                        remove_entry = true;
                        changed = true;
                    }
                    Some(BLUEZ_BATTERY_IFACE) if raw.battery.take().is_some() => {
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
        if remove_entry {
            state.bt_devices.remove(path);
        }
        if !changed {
            return;
        }
        let is_initial = !state.bt_has_baseline;
        snapshot_bt_event(&state.bt_devices, is_initial)
    };
    emit_event(inner, event);
}

fn handle_bluez_props_changed(
    inner: &Rc<RefCell<ServiceInner>>,
    obj_path: &str,
    params: &glib::Variant,
) {
    if params.n_children() < 2 {
        return;
    }
    let iface_var = params.child_value(0);
    let Some(iface) = iface_var.str() else {
        return;
    };
    if iface != BLUEZ_DEVICE_IFACE && iface != BLUEZ_BATTERY_IFACE {
        return;
    }
    let props = parse_a_sv(&params.child_value(1));
    if props.is_empty() {
        return;
    }
    let event = {
        let mut state = inner.borrow_mut();
        if state.cancellable.is_cancelled() {
            return;
        }
        let raw = state.bt_devices.entry(obj_path.to_owned()).or_default();
        if iface == BLUEZ_DEVICE_IFACE {
            raw.apply_device1(&props);
        } else {
            raw.apply_battery1(&props);
        }
        let is_initial = !state.bt_has_baseline;
        snapshot_bt_event(&state.bt_devices, is_initial)
    };
    emit_event(inner, event);
}

fn apply_interfaces_map(raw: &mut BtRawDevice, ifaces_var: &glib::Variant) -> bool {
    let mut changed = false;
    for i in 0..ifaces_var.n_children() {
        let entry = ifaces_var.child_value(i);
        let iface_var = entry.child_value(0);
        let props_var = entry.child_value(1);
        match iface_var.str() {
            Some(BLUEZ_DEVICE_IFACE) => {
                raw.apply_device1(&parse_a_sv(&props_var));
                changed = true;
            }
            Some(BLUEZ_BATTERY_IFACE) => {
                raw.apply_battery1(&parse_a_sv(&props_var));
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

fn snapshot_bt_event(map: &HashMap<String, BtRawDevice>, is_initial: bool) -> SystemEvent {
    let mut devices: Vec<BtDevice> = map
        .iter()
        .filter_map(|(path, raw)| raw.to_bt_device(path))
        .collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    SystemEvent::BluetoothUpdate {
        devices,
        is_initial,
    }
}

fn sync_meters_timer(inner: &Rc<RefCell<ServiceInner>>) {
    let (should_run, has_timer) = {
        let state = inner.borrow();
        (
            !state.cancellable.is_cancelled() && state.visible && state.meters_active,
            state.meters_timer.is_some(),
        )
    };

    if should_run && !has_timer {
        // Lấy mẫu ngay lập tức một lần khi mở Home / hiện lại layer, sau đó chạy mỗi 1000 ms.
        sample_proc_once(inner);
        let weak = Rc::downgrade(inner);
        let handle = spawn_local_handle(async move {
            loop {
                glib::timeout_future(Duration::from_millis(METERS_INTERVAL_MS)).await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                let keep_running = {
                    let state = inner.borrow();
                    !state.cancellable.is_cancelled() && state.visible && state.meters_active
                };
                if !keep_running {
                    let mut state = inner.borrow_mut();
                    state.meters_timer = None;
                    state.prev_cpu = None;
                    break;
                }
                sample_proc_once(&inner);
            }
        });
        inner.borrow_mut().meters_timer = handle;
    } else if !should_run && has_timer {
        let mut state = inner.borrow_mut();
        if let Some(handle) = state.meters_timer.take() {
            handle.abort();
        }
        state.prev_cpu = None;
    }
}

fn spawn_local_safe<F: std::future::Future<Output = ()> + 'static>(fut: F) {
    let _ = spawn_local_handle(fut);
}

fn spawn_local_handle<F: std::future::Future<Output = ()> + 'static>(
    fut: F,
) -> Option<glib::JoinHandle<()>> {
    let ctx = glib::MainContext::ref_thread_default();
    // Chỉ spawn khi luồng hiện tại đang sở hữu thread-default MainContext (production GTK
    // hoặc test chạy trong `with_thread_default`), tránh bỏ sót `TaskSource` `!Send` trên
    // `MainContext::default()` làm panic `ThreadGuard` khi `g_test_dbus_down` chạy.
    if !ctx.is_owner() {
        return None;
    }
    Some(ctx.spawn_local(fut))
}

fn sample_proc_once(inner: &Rc<RefCell<ServiceInner>>) {
    let stat_text = std::fs::read_to_string("/proc/stat").ok();
    let mem_text = std::fs::read_to_string("/proc/meminfo").ok();

    let (cpu_pct, ram_pct) = {
        let mut state = inner.borrow_mut();
        let cpu_pct = match stat_text.as_deref().and_then(parse_cpu_stat) {
            Some(curr) => {
                let pct = cpu_percent_since(state.prev_cpu, curr);
                state.prev_cpu = Some(curr);
                pct
            }
            None => 0,
        };
        let ram_pct = mem_text
            .as_deref()
            .and_then(parse_meminfo_percent)
            .unwrap_or(0);
        (cpu_pct, ram_pct)
    };
    emit_event(inner, SystemEvent::MetersTick { cpu_pct, ram_pct });
}

fn emit_event(inner: &Rc<RefCell<ServiceInner>>, event: SystemEvent) {
    let cb = Rc::clone(&inner.borrow().on_event);
    cb(event);
}

fn emit_log(inner: &Rc<RefCell<ServiceInner>>, level: LogLevel, msg: String) {
    let cb = Rc::clone(&inner.borrow().on_log);
    cb(level, msg);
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
            // Mở hộp `v` (variant lồng trong `a{sv}`) lấy giá trị bên trong.
            let inner = val_var.as_variant().unwrap_or(val_var);
            map.insert(key.to_owned(), inner);
        }
    }
    map
}

fn variant_as_bool(v: &glib::Variant) -> Option<bool> {
    v.get::<bool>()
}

fn variant_as_string(v: &glib::Variant) -> Option<String> {
    v.str().map(str::to_owned)
}

fn variant_as_u32(v: &glib::Variant) -> Option<u32> {
    v.get::<u32>()
        .or_else(|| v.get::<i32>().and_then(|n| u32::try_from(n).ok()))
        .or_else(|| v.get::<u64>().and_then(|n| u32::try_from(n).ok()))
        .or_else(|| v.get::<i64>().and_then(|n| u32::try_from(n).ok()))
}

fn variant_as_u8(v: &glib::Variant) -> Option<u8> {
    v.get::<u8>()
        .or_else(|| v.get::<u32>().map(|n| n.min(100) as u8))
        .or_else(|| v.get::<i32>().map(|n| n.clamp(0, 100) as u8))
        .or_else(|| {
            v.get::<f64>()
                .filter(|n| n.is_finite())
                .map(|n| n.clamp(0.0, 100.0).round() as u8)
        })
}

fn variant_as_f64(v: &glib::Variant) -> Option<f64> {
    v.get::<f64>()
        .or_else(|| v.get::<u32>().map(f64::from))
        .or_else(|| v.get::<i32>().map(f64::from))
        .or_else(|| v.get::<u8>().map(f64::from))
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use super::*;
    use crate::feature::ActivityUpdate;
    use crate::feature::system::state::{OsdDisplay, SystemEffect, SystemState};

    struct TestBusGuard(gio::TestDBus);

    impl Drop for TestBusGuard {
        fn drop(&mut self) {
            self.0.down();
        }
    }

    /// Khởi tạo `gio::TestDBus` (`up`/`down`) bên ngoài `ctx.spawn_local` để tránh
    /// `g_test_dbus_up/down` lặp lại `GMainContext` khi `futures_executor::enter` đang hoạt động
    /// (gây `EnterError` / `SIGABRT`).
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
            // Mỗi test chạy trên một MainContext riêng để không đụng độ giữa các luồng cargo test.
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
                "test async D-Bus quá hạn 5 giây"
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
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&(name, 0u32).to_variant()),
            Some(glib::VariantTy::new("(u)").unwrap()),
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await
        .expect("RequestName trên TestDBus");
    }

    fn build_a_sv(entries: &[(&str, glib::Variant)]) -> glib::Variant {
        let children: Vec<glib::Variant> = entries
            .iter()
            .map(|(k, v)| glib::Variant::from_dict_entry(&k.to_variant(), &v.to_variant()))
            .collect();
        glib::Variant::array_from_iter_with_type(
            &glib::VariantType::new("{sv}").unwrap(),
            children,
        )
    }

    async fn pump_until(mut pred: impl FnMut() -> bool) {
        for _ in 0..100 {
            if pred() {
                return;
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
    }

    #[test]
    fn upower_and_bluez_mock_dbus_drive_state_and_clean_teardown() {
        run_dbus_test(|addr| async move {
            let mock_conn = connect_test_bus(&addr).await;
            let client_conn = connect_test_bus(&addr).await;

            // 1. Đăng ký mock UPower DisplayDevice
            let upower_xml = r#"
                <node>
                  <interface name="org.freedesktop.DBus.Properties">
                    <method name="GetAll">
                      <arg type="s" name="interface" direction="in"/>
                      <arg type="a{sv}" name="props" direction="out"/>
                    </method>
                    <signal name="PropertiesChanged">
                      <arg type="s" name="interface"/>
                      <arg type="a{sv}" name="changed"/>
                      <arg type="as" name="invalidated"/>
                    </signal>
                  </interface>
                </node>
            "#;
            let upower_info = gio::DBusNodeInfo::for_xml(upower_xml).unwrap();
            let upower_iface = upower_info.lookup_interface(DBUS_PROPS_IFACE).unwrap();
            let upower_reg = mock_conn
                .register_object(UPOWER_DISPLAY_PATH, &upower_iface)
                .method_call(|_, _, _, _, method, _params, inv| {
                    if method == "GetAll" {
                        let dict = build_a_sv(&[
                            ("IsPresent", true.to_variant()),
                            ("State", 1u32.to_variant()), // Đang cắm sạc ban đầu
                            ("Percentage", 80.0f64.to_variant()),
                        ]);
                        inv.return_value(Some(&glib::Variant::tuple_from_iter([dict])));
                    }
                })
                .build()
                .unwrap();

            // 2. Đăng ký mock BlueZ ObjectManager
            let bluez_xml = r#"
                <node>
                  <interface name="org.freedesktop.DBus.ObjectManager">
                    <method name="GetManagedObjects">
                      <arg type="a{oa{sa{sv}}}" name="objects" direction="out"/>
                    </method>
                  </interface>
                </node>
            "#;
            let bluez_info = gio::DBusNodeInfo::for_xml(bluez_xml).unwrap();
            let bluez_iface = bluez_info.lookup_interface(DBUS_OBJMGR_IFACE).unwrap();
            let bluez_reg = mock_conn
                .register_object(BLUEZ_ROOT_PATH, &bluez_iface)
                .method_call(|_, _, _, _, method, _params, inv| {
                    if method == "GetManagedObjects" {
                        let dev1 = build_a_sv(&[
                            ("Alias", "Sony XM5".to_variant()),
                            ("Name", "WH-1000XM5".to_variant()),
                            ("Connected", false.to_variant()),
                        ]);
                        let ifaces = glib::Variant::array_from_iter_with_type(
                            &glib::VariantType::new("{sa{sv}}").unwrap(),
                            [glib::Variant::from_dict_entry(
                                &BLUEZ_DEVICE_IFACE.to_variant(),
                                &dev1,
                            )],
                        );
                        let obj_path =
                            glib::variant::ObjectPath::try_from("/org/bluez/hci0/dev_11_22")
                                .unwrap();
                        let objs = glib::Variant::array_from_iter_with_type(
                            &glib::VariantType::new("{oa{sa{sv}}}").unwrap(),
                            [glib::Variant::from_dict_entry(
                                &obj_path.to_variant(),
                                &ifaces,
                            )],
                        );
                        inv.return_value(Some(&glib::Variant::tuple_from_iter([objs])));
                    }
                })
                .build()
                .unwrap();

            request_name(&mock_conn, UPOWER_BUS).await;
            request_name(&mock_conn, BLUEZ_BUS).await;

            // Thu thập các effect & log từ SystemState
            let state = Rc::new(RefCell::new(SystemState::new()));
            let osds = Rc::new(RefCell::new(Vec::<OsdDisplay>::new()));
            let activities = Rc::new(RefCell::new(Vec::<ActivityUpdate>::new()));
            let logs = Rc::new(RefCell::new(Vec::<(LogLevel, String)>::new()));
            let meters_count = Rc::new(RefCell::new(0usize));

            let (state_c, osds_c, act_c, meters_c) = (
                Rc::clone(&state),
                Rc::clone(&osds),
                Rc::clone(&activities),
                Rc::clone(&meters_count),
            );
            let logs_c = Rc::clone(&logs);

            let service = SystemService::start_with_connection(
                client_conn.clone(),
                Rc::new(move |ev| {
                    let is_meters = matches!(ev, SystemEvent::MetersTick { .. });
                    let prev = std::mem::take(&mut *state_c.borrow_mut());
                    let (next, effects) = prev.apply(ev, 1000);
                    *state_c.borrow_mut() = next;
                    if is_meters {
                        *meters_c.borrow_mut() += 1;
                    }
                    for fx in effects {
                        match fx {
                            SystemEffect::UpdateCollapsedView(d) => osds_c.borrow_mut().push(d),
                            SystemEffect::Activity(a) => act_c.borrow_mut().push(a),
                            _ => {}
                        }
                    }
                }),
                Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            );

            assert_eq!(service.subscription_count(), 5);
            assert!(!service.has_meters_timer());

            // Chờ baseline của UPower & BlueZ tải xong → 0 OSD giả lúc khởi động.
            pump_until(|| {
                let s = state.borrow();
                s.power.is_some() && !s.bt_devices.is_empty()
            })
            .await;
            assert!(state.borrow().power.is_some());
            assert_eq!(state.borrow().bt_devices.len(), 1);
            assert!(osds.borrow().is_empty());

            // Rút sạc (State = 2) → OSD PowerBattery
            let changed = build_a_sv(&[("State", 2u32.to_variant())]);
            let empty_inv = Vec::<String>::new().to_variant();
            mock_conn
                .emit_signal(
                    None,
                    UPOWER_DISPLAY_PATH,
                    DBUS_PROPS_IFACE,
                    "PropertiesChanged",
                    Some(&glib::Variant::tuple_from_iter([
                        UPOWER_DEVICE_IFACE.to_variant(),
                        changed,
                        empty_inv.clone(),
                    ])),
                )
                .unwrap();

            pump_until(|| !osds.borrow().is_empty()).await;
            assert_eq!(
                osds.borrow().last(),
                Some(&OsdDisplay::PowerBattery {
                    percentage: Some(80)
                })
            );

            // Pin tụt qua ngưỡng 20% → OSD LowBattery
            let low_changed = build_a_sv(&[("Percentage", 19.0f64.to_variant())]);
            mock_conn
                .emit_signal(
                    None,
                    UPOWER_DISPLAY_PATH,
                    DBUS_PROPS_IFACE,
                    "PropertiesChanged",
                    Some(&glib::Variant::tuple_from_iter([
                        UPOWER_DEVICE_IFACE.to_variant(),
                        low_changed,
                        empty_inv.clone(),
                    ])),
                )
                .unwrap();

            pump_until(|| osds.borrow().len() >= 2).await;
            assert_eq!(
                osds.borrow().last(),
                Some(&OsdDisplay::LowBattery { percentage: 19 })
            );

            // BlueZ thiết bị kết nối + có Battery1.Percentage → OSD Bluetooth
            let bt_dev_changed = build_a_sv(&[("Connected", true.to_variant())]);
            mock_conn
                .emit_signal(
                    None,
                    "/org/bluez/hci0/dev_11_22",
                    DBUS_PROPS_IFACE,
                    "PropertiesChanged",
                    Some(&glib::Variant::tuple_from_iter([
                        BLUEZ_DEVICE_IFACE.to_variant(),
                        bt_dev_changed,
                        empty_inv.clone(),
                    ])),
                )
                .unwrap();

            pump_until(|| osds.borrow().len() >= 3).await;
            assert_eq!(
                osds.borrow().last(),
                Some(&OsdDisplay::Bluetooth {
                    name: "Sony XM5".into(),
                    connected: true,
                    battery: None,
                })
            );

            // BlueZ thêm thiết bị mới qua InterfacesAdded (đã kết nối + pin 92%)
            let new_dev = build_a_sv(&[
                ("Name", "AirPods".to_variant()),
                ("Connected", true.to_variant()),
            ]);
            let new_bat = build_a_sv(&[("Percentage", 92u8.to_variant())]);
            let new_ifaces = glib::Variant::array_from_iter_with_type(
                &glib::VariantType::new("{sa{sv}}").unwrap(),
                [
                    glib::Variant::from_dict_entry(&BLUEZ_DEVICE_IFACE.to_variant(), &new_dev),
                    glib::Variant::from_dict_entry(&BLUEZ_BATTERY_IFACE.to_variant(), &new_bat),
                ],
            );
            let new_path =
                glib::variant::ObjectPath::try_from("/org/bluez/hci0/dev_33_44").unwrap();
            mock_conn
                .emit_signal(
                    None,
                    BLUEZ_ROOT_PATH,
                    DBUS_OBJMGR_IFACE,
                    "InterfacesAdded",
                    Some(&glib::Variant::tuple_from_iter([
                        new_path.to_variant(),
                        new_ifaces,
                    ])),
                )
                .unwrap();

            pump_until(|| osds.borrow().len() >= 4).await;
            assert_eq!(
                osds.borrow().last(),
                Some(&OsdDisplay::Bluetooth {
                    name: "AirPods".into(),
                    connected: true,
                    battery: Some(92),
                })
            );

            // BlueZ gỡ Device1 qua InterfacesRemoved → OSD ngắt kết nối
            let removed_ifaces = [BLUEZ_DEVICE_IFACE].to_variant();
            mock_conn
                .emit_signal(
                    None,
                    BLUEZ_ROOT_PATH,
                    DBUS_OBJMGR_IFACE,
                    "InterfacesRemoved",
                    Some(&glib::Variant::tuple_from_iter([
                        new_path.to_variant(),
                        removed_ifaces,
                    ])),
                )
                .unwrap();

            pump_until(|| osds.borrow().len() >= 5).await;
            assert_eq!(
                osds.borrow().last(),
                Some(&OsdDisplay::Bluetooth {
                    name: "AirPods".into(),
                    connected: false,
                    battery: Some(92),
                })
            );

            // Kiểm tra timer /proc 1000 ms chỉ bật khi meters_active && visible
            service.set_meters_active(true);
            assert!(service.has_meters_timer());
            assert_eq!(*meters_count.borrow(), 1);

            service.set_visible(false);
            assert!(!service.has_meters_timer());

            service.set_visible(true);
            assert!(service.has_meters_timer());

            service.set_meters_active(false);
            assert!(!service.has_meters_timer());

            // Kiểm tra log sạch (không có "error" hoặc "failed" ở bất kỳ mức nào).
            for (_, msg) in logs.borrow().iter() {
                let lower = msg.to_lowercase();
                assert!(!lower.contains("error") && !lower.contains("failed"), "{msg}");
            }

            // Drop service: gỡ toàn bộ subscription và timer.
            let inner_weak = Rc::downgrade(&service.inner);
            drop(service);
            if let Some(inner) = inner_weak.upgrade() {
                assert!(inner.borrow().subscriptions.is_empty());
                assert!(inner.borrow().meters_timer.is_none());
            }

            let _ = mock_conn.unregister_object(upower_reg);
            let _ = mock_conn.unregister_object(bluez_reg);
            let _ = mock_conn.close_future().await;
            let _ = client_conn.close_future().await;
        });
    }

    #[test]
    fn missing_upower_and_bluez_log_strictly_at_debug_without_error_or_failed() {
        run_dbus_test(|addr| async move {
            let client_conn = connect_test_bus(&addr).await;

            let logs = Rc::new(RefCell::new(Vec::<(LogLevel, String)>::new()));
            let logs_c = Rc::clone(&logs);
            let service = SystemService::start_with_connection(
                client_conn.clone(),
                Rc::new(|_| {}),
                Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            );

            pump_until(|| logs.borrow().len() >= 2).await;
            assert!(logs.borrow().len() >= 2);
            for (lvl, msg) in logs.borrow().iter() {
                assert_eq!(*lvl, LogLevel::Debug, "{msg}");
                let lower = msg.to_lowercase();
                assert!(!lower.contains("error") && !lower.contains("failed"), "{msg}");
            }

            drop(service);
            let _ = client_conn.close_future().await;
        });
    }

    #[test]
    fn rapid_meters_and_visibility_toggling_and_drop_leave_zero_leaked_timers() {
        run_dbus_test(|addr| async move {
            let client_conn = connect_test_bus(&addr).await;

            let meters_count = Rc::new(RefCell::new(0usize));
            let meters_c = Rc::clone(&meters_count);
            let logs = Rc::new(RefCell::new(Vec::<(LogLevel, String)>::new()));
            let logs_c = Rc::clone(&logs);

            let service = SystemService::start_with_connection(
                client_conn.clone(),
                Rc::new(move |ev| {
                    if matches!(ev, SystemEvent::MetersTick { .. }) {
                        *meters_c.borrow_mut() += 1;
                    }
                }),
                Rc::new(move |lvl, msg| logs_c.borrow_mut().push((lvl, msg))),
            );

            // Bật tắt dồn dập set_meters_active và set_visible nhiều chu kỳ liên tiếp.
            for _ in 0..10 {
                service.set_meters_active(true);
                assert!(service.has_meters_timer());
                service.set_visible(false);
                assert!(!service.has_meters_timer());
                service.set_visible(true);
                assert!(service.has_meters_timer());
                service.set_meters_active(false);
                assert!(!service.has_meters_timer());
            }

            // Bật lại timer rồi drop(service) trực tiếp khi timer đang chạy → 0 tick sau khi drop.
            service.set_meters_active(true);
            assert!(service.has_meters_timer());
            let count_before_drop = *meters_count.borrow();
            let inner_weak = Rc::downgrade(&service.inner);
            drop(service);

            if let Some(inner) = inner_weak.upgrade() {
                assert!(inner.borrow().subscriptions.is_empty());
                assert!(inner.borrow().meters_timer.is_none());
            }

            // Chờ quá 1 chu kỳ 1000 ms để xác nhận timer đã bị huỷ thật sự.
            glib::timeout_future(Duration::from_millis(1150)).await;
            assert_eq!(*meters_count.borrow(), count_before_drop);

            for (lvl, msg) in logs.borrow().iter() {
                assert_eq!(*lvl, LogLevel::Debug, "{msg}");
                let lower = msg.to_lowercase();
                assert!(!lower.contains("error") && !lower.contains("failed"), "{msg}");
            }
            let _ = client_conn.close_future().await;
        });
    }
}
