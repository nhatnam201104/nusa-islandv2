//! Máy trạng thái thuần của feature `system` (Mốc 3): bất biến, không GTK, không D-Bus.
//!
//! Mọi sự kiện từ extension (`system.osd`, `system.audio_state`), dịch vụ nền (`UPower`, `BlueZ`,
//! `/proc`) và thao tác người dùng (`UserAudioCmd`) đều đi qua [`SystemState::apply`].

use std::collections::{BTreeMap, HashSet};

use super::meters::{CPU_SAMPLES, MetersSnapshot, RAM_SAMPLES, SampleRing};
use super::protocol::{AudioNode as WireAudioNode, AudioOutput as WireAudioOutput, OsdKind, SystemOut};
use crate::feature::{ActivityKind, ActivityUpdate};

/// Thời gian hiển thị mỗi OSD trên notch thu gọn (ms).
pub const OSD_DURATION_MS: u32 = 1500;
/// Giới hạn độ dài tên nút âm thanh / thiết bị khi lưu vào state.
pub const MAX_NAME_CHARS: usize = 128;

/// Nút âm thanh đã chuẩn hoá để hiển thị trong ô `HomeSlot::Mixer`.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioNode {
    pub id: u32,
    pub name: String,
    pub volume: f64,
    pub muted: bool,
    pub icon: Option<String>,
}

impl From<&WireAudioNode> for AudioNode {
    fn from(node: &WireAudioNode) -> Self {
        Self {
            id: node.id,
            name: truncate_chars(&node.name, MAX_NAME_CHARS),
            volume: node.volume,
            muted: node.muted,
            icon: node.icon.clone(),
        }
    }
}

/// Thiết bị đầu ra âm thanh đã chuẩn hoá để hiển thị trong `View::MusicOutput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: u32,
    pub name: String,
    pub origin: Option<String>,
    pub icon: Option<String>,
    pub active: bool,
    pub battery: Option<u8>,
}

impl From<&WireAudioOutput> for AudioOutput {
    fn from(out: &WireAudioOutput) -> Self {
        Self {
            id: out.id,
            name: truncate_chars(&out.name, MAX_NAME_CHARS),
            origin: out
                .origin
                .as_deref()
                .map(|s| truncate_chars(s, MAX_NAME_CHARS)),
            icon: out.icon.clone(),
            active: out.active,
            battery: None,
        }
    }
}

/// Trạng thái bộ trộn âm thanh (loa chính, stream ứng dụng và thiết bị đầu ra giữ nguyên thứ tự).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioState {
    pub master: Option<AudioNode>,
    pub apps: Vec<AudioNode>,
    pub outputs: Vec<AudioOutput>,
}

/// Bản chụp nguồn/pin từ UPower `DisplayDevice`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerSnapshot {
    pub is_present: bool,
    pub on_battery: bool,
    pub percentage: f64,
}

/// Thông tin một thiết bị Bluetooth từ BlueZ (`Device1` + `Battery1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDevice {
    pub path: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}

/// Nội dung OSD đang hiển thị trên thanh thu gọn `312 × 34`.
#[derive(Debug, Clone, PartialEq)]
pub enum OsdDisplay {
    Level {
        kind: OsdKind,
        level: f64,
        muted: bool,
        icon: Option<String>,
        label: Option<String>,
    },
    PowerAc {
        percentage: Option<u8>,
    },
    PowerBattery {
        percentage: Option<u8>,
    },
    LowBattery {
        percentage: u8,
    },
    Bluetooth {
        name: String,
        connected: bool,
        battery: Option<u8>,
    },
}

/// Các sự kiện đầu vào cho máy trạng thái [`SystemState`].
#[derive(Debug, Clone, PartialEq)]
pub enum SystemEvent {
    Osd {
        kind: OsdKind,
        level: f64,
        muted: bool,
        icon: Option<String>,
        label: Option<String>,
    },
    PowerUpdate {
        is_present: bool,
        on_battery: bool,
        percentage: f64,
        is_initial: bool,
    },
    BluetoothUpdate {
        devices: Vec<BtDevice>,
        is_initial: bool,
    },
    AudioState {
        master: Option<WireAudioNode>,
        apps: Vec<WireAudioNode>,
        outputs: Vec<WireAudioOutput>,
    },
    MetersTick {
        cpu_pct: u8,
        ram_pct: u8,
    },
    UserAudioCmd(SystemOut),
}

/// Hệ quả đầu ra do [`SystemState::apply`] sinh ra để `mod.rs` thực thi.
#[derive(Debug, Clone, PartialEq)]
pub enum SystemEffect {
    Send(SystemOut),
    Activity(ActivityUpdate),
    UpdateCollapsedView(OsdDisplay),
    UpdateMixerView(AudioState),
    UpdateMetersView(MetersSnapshot),
}

/// Toàn bộ trạng thái bất biến của feature `system`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemState {
    pub active_osd: Option<OsdDisplay>,
    pub last_osd_ms: Option<u64>,
    pub audio: AudioState,
    pub power: Option<PowerSnapshot>,
    pub bt_devices: BTreeMap<String, BtDevice>,
    cpu_ring: SampleRing<CPU_SAMPLES>,
    ram_ring: SampleRing<RAM_SAMPLES>,
    last_cpu_pct: u8,
    last_ram_pct: u8,
}

impl SystemState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bản chụp hiện tại cho `HomeSlot::Meters`.
    pub fn meters_snapshot(&self) -> MetersSnapshot {
        MetersSnapshot {
            cpu_pct: self.last_cpu_pct,
            ram_pct: self.last_ram_pct,
            cpu_samples: self.cpu_ring.to_vec(),
            ram_samples: self.ram_ring.to_vec(),
        }
    }

    /// Áp một sự kiện vào `self` tại thời điểm `now_ms`, trả về trạng thái mới và các hệ quả.
    pub fn apply(mut self, event: SystemEvent, now_ms: u64) -> (Self, Vec<SystemEffect>) {
        let mut effects = Vec::new();
        match event {
            SystemEvent::Osd {
                kind,
                level,
                muted,
                icon,
                label,
            } => {
                let display = OsdDisplay::Level {
                    kind,
                    level,
                    muted,
                    icon,
                    label: label.map(|s| truncate_chars(&s, MAX_NAME_CHARS)),
                };
                self.emit_osd(display, now_ms, &mut effects);
            }
            SystemEvent::PowerUpdate {
                is_present,
                on_battery,
                percentage,
                is_initial,
            } => {
                let next = PowerSnapshot {
                    is_present,
                    on_battery,
                    percentage,
                };
                if is_initial {
                    self.power = Some(next);
                    return (self, effects);
                }
                if self.power == Some(next) {
                    return (self, effects);
                }
                let prev = self.power;
                self.power = Some(next);
                if is_present && let Some(prev) = prev.filter(|p| p.is_present) {
                    let pct = clamp_pct(percentage);
                    if prev.on_battery != on_battery {
                        let display = if on_battery {
                            OsdDisplay::PowerBattery { percentage: pct }
                        } else {
                            OsdDisplay::PowerAc { percentage: pct }
                        };
                        self.emit_osd(display, now_ms, &mut effects);
                    }
                    if on_battery
                        && ((prev.percentage > 20.0 && percentage <= 20.0)
                            || (prev.percentage > 10.0 && percentage <= 10.0))
                        && let Some(pct_u8) = pct
                    {
                        self.emit_osd(
                            OsdDisplay::LowBattery { percentage: pct_u8 },
                            now_ms,
                            &mut effects,
                        );
                    }
                }
            }
            SystemEvent::BluetoothUpdate {
                devices,
                is_initial,
            } => {
                let next_map: BTreeMap<String, BtDevice> = devices
                    .into_iter()
                    .map(|mut d| {
                        d.name = truncate_chars(&d.name, MAX_NAME_CHARS);
                        (d.path.clone(), d)
                    })
                    .collect();
                if is_initial {
                    self.bt_devices = next_map;
                    if self.refresh_outputs_battery() {
                        effects.push(SystemEffect::UpdateMixerView(self.audio.clone()));
                    }
                    return (self, effects);
                }
                if self.bt_devices == next_map {
                    return (self, effects);
                }
                let mut transition: Option<OsdDisplay> = None;
                for (path, dev) in &next_map {
                    let was_connected = self.bt_devices.get(path).is_some_and(|p| p.connected);
                    if was_connected != dev.connected {
                        transition = Some(OsdDisplay::Bluetooth {
                            name: dev.name.clone(),
                            connected: dev.connected,
                            battery: dev.battery,
                        });
                    }
                }
                for (path, prev) in &self.bt_devices {
                    if prev.connected && !next_map.contains_key(path) {
                        transition = Some(OsdDisplay::Bluetooth {
                            name: prev.name.clone(),
                            connected: false,
                            battery: prev.battery,
                        });
                    }
                }
                self.bt_devices = next_map;
                if self.refresh_outputs_battery() {
                    effects.push(SystemEffect::UpdateMixerView(self.audio.clone()));
                }
                if let Some(display) = transition {
                    self.emit_osd(display, now_ms, &mut effects);
                }
            }
            SystemEvent::AudioState {
                master,
                apps,
                outputs,
            } => {
                let mut seen_ids = HashSet::with_capacity(outputs.len());
                let mut next_outputs = Vec::with_capacity(outputs.len());
                for out in &outputs {
                    if seen_ids.insert(out.id) {
                        let mut item = AudioOutput::from(out);
                        item.battery = match_bt_battery(&item, &self.bt_devices);
                        next_outputs.push(item);
                    }
                }
                let next = AudioState {
                    master: master.as_ref().map(AudioNode::from),
                    apps: apps.iter().map(AudioNode::from).collect(),
                    outputs: next_outputs,
                };
                if next != self.audio {
                    self.audio = next.clone();
                    effects.push(SystemEffect::UpdateMixerView(next));
                }
            }
            SystemEvent::MetersTick { cpu_pct, ram_pct } => {
                let cpu = cpu_pct.min(100);
                let ram = ram_pct.min(100);
                self.last_cpu_pct = cpu;
                self.last_ram_pct = ram;
                self.cpu_ring.push_percent(cpu);
                self.ram_ring.push_percent(ram);
                effects.push(SystemEffect::UpdateMetersView(self.meters_snapshot()));
            }
            SystemEvent::UserAudioCmd(cmd) => {
                effects.push(SystemEffect::Send(cmd));
            }
        }
        (self, effects)
    }

    fn emit_osd(&mut self, display: OsdDisplay, now_ms: u64, effects: &mut Vec<SystemEffect>) {
        self.active_osd = Some(display.clone());
        self.last_osd_ms = Some(now_ms);
        // Nếu có nhiều sự kiện OSD trong cùng một lượt apply, giữ bản mới nhất.
        effects.retain(|e| {
            !matches!(
                e,
                SystemEffect::Activity(_) | SystemEffect::UpdateCollapsedView(_)
            )
        });
        effects.push(SystemEffect::UpdateCollapsedView(display));
        effects.push(SystemEffect::Activity(ActivityUpdate {
            on: true,
            kind: ActivityKind::Short {
                ms: OSD_DURATION_MS,
            },
        }));
    }

    fn refresh_outputs_battery(&mut self) -> bool {
        let mut changed = false;
        for out in &mut self.audio.outputs {
            let next_bat = match_bt_battery(out, &self.bt_devices);
            if out.battery != next_bat {
                out.battery = next_bat;
                changed = true;
            }
        }
        changed
    }
}

fn match_bt_battery(
    output: &AudioOutput,
    bt_devices: &BTreeMap<String, BtDevice>,
) -> Option<u8> {
    let origin = output
        .origin
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let name = Some(output.name.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let candidates: Vec<_> = bt_devices
        .values()
        .filter(|bt| bt.connected && bt.battery.is_some())
        .filter_map(|bt| {
            let bt_name = bt.name.trim().to_lowercase();
            if bt_name.is_empty() {
                return None;
            }
            Some((bt_name, bt.battery))
        })
        .collect();

    for (bt_name, battery) in &candidates {
        if origin.as_deref() == Some(bt_name.as_str())
            || name.as_deref() == Some(bt_name.as_str())
        {
            return *battery;
        }
    }
    for (bt_name, battery) in &candidates {
        let matches_origin = origin
            .as_deref()
            .is_some_and(|o| o.contains(bt_name.as_str()) || bt_name.contains(o));
        let matches_name = name
            .as_deref()
            .is_some_and(|n| n.contains(bt_name.as_str()) || bt_name.contains(n));
        if matches_origin || matches_name {
            return *battery;
        }
    }
    None
}

fn clamp_pct(v: f64) -> Option<u8> {
    v.is_finite().then(|| v.clamp(0.0, 100.0).round() as u8)
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_osd_events_update_display_and_extend_1500ms_window() {
        let s0 = SystemState::new();
        let (s1, fx1) = s0.apply(
            SystemEvent::Osd {
                kind: OsdKind::Volume,
                level: 0.4,
                muted: false,
                icon: Some("audio-volume-medium-symbolic".into()),
                label: None,
            },
            1000,
        );
        assert_eq!(s1.last_osd_ms, Some(1000));
        assert_eq!(
            fx1,
            vec![
                SystemEffect::UpdateCollapsedView(OsdDisplay::Level {
                    kind: OsdKind::Volume,
                    level: 0.4,
                    muted: false,
                    icon: Some("audio-volume-medium-symbolic".into()),
                    label: None,
                }),
                SystemEffect::Activity(ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Short { ms: 1500 },
                }),
            ]
        );

        // Sự kiện OSD tiếp theo ở t = 1800ms phải gia hạn thêm 1500ms.
        let (s2, fx2) = s1.apply(
            SystemEvent::Osd {
                kind: OsdKind::Brightness,
                level: 0.75,
                muted: false,
                icon: None,
                label: Some("Built-in".into()),
            },
            1800,
        );
        assert_eq!(s2.last_osd_ms, Some(1800));
        assert!(matches!(
            fx2.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::Level {
                    kind: OsdKind::Brightness,
                    ..
                }),
                SystemEffect::Activity(ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Short { ms: 1500 }
                })
            ]
        ));
    }

    #[test]
    fn power_initial_records_baseline_without_false_osd_and_gates_desktop_without_battery() {
        // Laptop đang cắm sạc sẵn lúc khởi động → 0 OSD.
        let (s1, fx1) = SystemState::new().apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: false,
                percentage: 85.0,
                is_initial: true,
            },
            100,
        );
        assert!(fx1.is_empty());

        // Bản chụp giống hệt → 0 effect.
        let (s2, fx2) = s1.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: false,
                percentage: 85.0,
                is_initial: false,
            },
            200,
        );
        assert!(fx2.is_empty());

        // Rút sạc → OSD PowerBattery.
        let (s3, fx3) = s2.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: true,
                percentage: 85.0,
                is_initial: false,
            },
            300,
        );
        assert!(matches!(
            fx3.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::PowerBattery {
                    percentage: Some(85)
                }),
                SystemEffect::Activity(ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Short { ms: 1500 }
                })
            ]
        ));

        // Cắm sạc lại → OSD PowerAc.
        let (s4, fx4) = s3.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: false,
                percentage: 85.0,
                is_initial: false,
            },
            400,
        );
        assert!(matches!(
            fx4.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::PowerAc {
                    percentage: Some(85)
                }),
                _
            ]
        ));

        // Rút sạc ở 25%, giảm qua mốc 20% và 10% → LowBattery; giảm 19% -> 18% → không lặp.
        let (s5, _) = s4.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: true,
                percentage: 25.0,
                is_initial: false,
            },
            500,
        );
        let (s6, fx6) = s5.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: true,
                percentage: 20.0,
                is_initial: false,
            },
            600,
        );
        assert!(matches!(
            fx6.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::LowBattery { percentage: 20 }),
                _
            ]
        ));
        let (s7, fx7) = s6.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: true,
                percentage: 19.0,
                is_initial: false,
            },
            700,
        );
        assert!(fx7.is_empty());
        let (_s8, fx8) = s7.apply(
            SystemEvent::PowerUpdate {
                is_present: true,
                on_battery: true,
                percentage: 10.0,
                is_initial: false,
            },
            800,
        );
        assert!(matches!(
            fx8.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::LowBattery { percentage: 10 }),
                _
            ]
        ));

        // Desktop không có pin (`is_present == false`) không bao giờ phát OSD kể cả percentage = 0.
        let (d1, fx_d1) = SystemState::new().apply(
            SystemEvent::PowerUpdate {
                is_present: false,
                on_battery: false,
                percentage: 0.0,
                is_initial: true,
            },
            100,
        );
        assert!(fx_d1.is_empty());
        let (_d2, fx_d2) = d1.apply(
            SystemEvent::PowerUpdate {
                is_present: false,
                on_battery: true,
                percentage: 0.0,
                is_initial: false,
            },
            200,
        );
        assert!(fx_d2.is_empty());
    }

    #[test]
    fn bluetooth_emits_only_on_connection_transitions_after_initial() {
        let dev = |connected: bool, battery: Option<u8>| BtDevice {
            path: "/org/bluez/hci0/dev_AA_BB".into(),
            name: "Headphones".into(),
            connected,
            battery,
        };
        let (s1, fx1) = SystemState::new().apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![dev(false, None)],
                is_initial: true,
            },
            100,
        );
        assert!(fx1.is_empty());

        // Không đổi → 0 effect.
        let (s2, fx2) = s1.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![dev(false, None)],
                is_initial: false,
            },
            200,
        );
        assert!(fx2.is_empty());

        // Kết nối kèm % pin → OSD Bluetooth.
        let (s3, fx3) = s2.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![dev(true, Some(80))],
                is_initial: false,
            },
            300,
        );
        assert_eq!(
            fx3,
            vec![
                SystemEffect::UpdateCollapsedView(OsdDisplay::Bluetooth {
                    name: "Headphones".into(),
                    connected: true,
                    battery: Some(80),
                }),
                SystemEffect::Activity(ActivityUpdate {
                    on: true,
                    kind: ActivityKind::Short { ms: 1500 },
                }),
            ]
        );

        // Chỉ đổi % pin khi vẫn đang kết nối → không bắn lại OSD.
        let (s4, fx4) = s3.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![dev(true, Some(75))],
                is_initial: false,
            },
            400,
        );
        assert!(fx4.is_empty());

        // Thiết bị bị gỡ khỏi ObjectManager khi đang kết nối → OSD ngắt kết nối.
        let (_s5, fx5) = s4.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![],
                is_initial: false,
            },
            500,
        );
        assert!(matches!(
            fx5.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::Bluetooth {
                    connected: false,
                    ..
                }),
                _
            ]
        ));
    }

    #[test]
    fn audio_state_preserves_order_for_many_apps_truncates_and_dedups() {
        let long_name = "A".repeat(200);
        let mk = |id: u32, name: &str| WireAudioNode {
            id,
            name: name.into(),
            volume: 0.7,
            muted: false,
            icon: None,
        };
        let apps = vec![mk(10, "Firefox"), mk(20, "Spotify"), mk(30, &long_name)];

        let (s1, fx1) = SystemState::new().apply(
            SystemEvent::AudioState {
                master: Some(mk(1, "Speakers")),
                apps: apps.clone(),
                outputs: vec![],
            },
            100,
        );
        assert_eq!(fx1.len(), 1);
        match &fx1[0] {
            SystemEffect::UpdateMixerView(audio) => {
                assert_eq!(
                    audio.apps.iter().map(|a| a.id).collect::<Vec<_>>(),
                    vec![10, 20, 30]
                );
                assert_eq!(audio.apps[2].name.chars().count(), MAX_NAME_CHARS);
            }
            other => panic!("kỳ vọng UpdateMixerView, gặp {other:?}"),
        }

        // Gửi lại y hệt → khử lặp, 0 effect.
        let (_s2, fx2) = s1.apply(
            SystemEvent::AudioState {
                master: Some(mk(1, "Speakers")),
                apps,
                outputs: vec![],
            },
            200,
        );
        assert!(fx2.is_empty());
    }

    #[test]
    fn meters_tick_and_user_audio_cmd_emit_expected_effects() {
        let (s1, fx1) = SystemState::new().apply(
            SystemEvent::MetersTick {
                cpu_pct: 42,
                ram_pct: 68,
            },
            100,
        );
        match fx1.as_slice() {
            [SystemEffect::UpdateMetersView(snap)] => {
                assert_eq!(snap.cpu_pct, 42);
                assert_eq!(snap.ram_pct, 68);
                assert_eq!(snap.cpu_samples.len(), CPU_SAMPLES);
                assert_eq!(snap.ram_samples.len(), RAM_SAMPLES);
                assert_eq!(snap.cpu_samples.last().copied(), Some(0.42));
                assert_eq!(snap.ram_samples.last().copied(), Some(0.68));
            }
            other => panic!("kỳ vọng UpdateMetersView, gặp {other:?}"),
        }

        let cmd = SystemOut::set_volume(0.55);
        let (_s2, fx2) = s1.apply(SystemEvent::UserAudioCmd(cmd.clone()), 200);
        assert_eq!(fx2, vec![SystemEffect::Send(cmd)]);
    }

    #[test]
    fn desktop_without_battery_and_multi_device_bt_and_unsorted_apps_edge_cases() {
        // 1. Desktop không có pin: đổi on_battery, tụt qua 20%/10% và NaN tuyệt đối không phát OSD.
        let mut desktop = SystemState::new();
        for (idx, (on_bat, pct, init)) in [
            (false, 0.0, true),
            (true, 50.0, false),
            (true, 19.0, false),
            (true, 5.0, false),
            (false, f64::NAN, false),
        ]
        .into_iter()
        .enumerate()
        {
            let (next, fx) = desktop.apply(
                SystemEvent::PowerUpdate {
                    is_present: false,
                    on_battery: on_bat,
                    percentage: pct,
                    is_initial: init,
                },
                (idx as u64 + 1) * 100,
            );
            assert!(fx.is_empty(), "desktop không pin không được phát OSD ở bước {idx}");
            desktop = next;
        }

        // 2. BlueZ nhiều thiết bị: cập nhật % pin thiết bị đang kết nối không bắn lại OSD,
        // đồng thời thiết bị thứ 2 kết nối/ngắt kết nối vẫn giữ đúng pin mới nhất.
        let bt1 = |connected: bool, battery: Option<u8>| BtDevice {
            path: "/org/bluez/hci0/dev_11".into(),
            name: "Buds".into(),
            connected,
            battery,
        };
        let bt2 = |connected: bool, battery: Option<u8>| BtDevice {
            path: "/org/bluez/hci0/dev_22".into(),
            name: "Keyboard".into(),
            connected,
            battery,
        };
        let (b1, fx_b1) = SystemState::new().apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt1(true, Some(90)), bt2(false, Some(60))],
                is_initial: true,
            },
            100,
        );
        assert!(fx_b1.is_empty());

        // dev_11 đổi pin 90 -> 20, dev_22 kết nối → chỉ phát OSD kết nối cho Keyboard.
        let (b2, fx_b2) = b1.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt1(true, Some(20)), bt2(true, Some(60))],
                is_initial: false,
            },
            200,
        );
        assert!(matches!(
            fx_b2.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::Bluetooth {
                    name,
                    connected: true,
                    battery: Some(60),
                }),
                _
            ] if name == "Keyboard"
        ));

        // dev_11 đổi pin tiếp 20 -> 15 (không đổi trạng thái kết nối) → 0 effect.
        let (b3, fx_b3) = b2.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt1(true, Some(15)), bt2(true, Some(60))],
                is_initial: false,
            },
            300,
        );
        assert!(fx_b3.is_empty());

        // dev_11 ngắt kết nối → OSD ngắt phải mang mức pin 15 mới nhất.
        let (_b4, fx_b4) = b3.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt1(false, Some(15)), bt2(true, Some(60))],
                is_initial: false,
            },
            400,
        );
        assert!(matches!(
            fx_b4.as_slice(),
            [
                SystemEffect::UpdateCollapsedView(OsdDisplay::Bluetooth {
                    name,
                    connected: false,
                    battery: Some(15),
                }),
                _
            ] if name == "Buds"
        ));

        // 3. >2 app giữ nguyên thứ tự không sắp xếp theo ID và nhận biết khi đổi thứ tự.
        let mk = |id: u32, name: &str| WireAudioNode {
            id,
            name: name.into(),
            volume: 0.5,
            muted: false,
            icon: None,
        };
        let (a1, fx_a1) = SystemState::new().apply(
            SystemEvent::AudioState {
                master: None,
                apps: vec![mk(40, "D"), mk(10, "A"), mk(30, "C"), mk(20, "B")],
                outputs: vec![],
            },
            100,
        );
        assert!(matches!(
            fx_a1.as_slice(),
            [SystemEffect::UpdateMixerView(audio)]
                if audio.apps.iter().map(|n| n.id).collect::<Vec<_>>() == vec![40, 10, 30, 20]
        ));
        let (_a2, fx_a2) = a1.apply(
            SystemEvent::AudioState {
                master: None,
                apps: vec![mk(10, "A"), mk(40, "D"), mk(30, "C"), mk(20, "B")],
                outputs: vec![],
            },
            200,
        );
        assert!(matches!(
            fx_a2.as_slice(),
            [SystemEffect::UpdateMixerView(audio)]
                if audio.apps.iter().map(|n| n.id).collect::<Vec<_>>() == vec![10, 40, 30, 20]
        ));
    }

    #[test]
    fn outputs_dedup_truncate_and_match_bluetooth_battery_by_origin_and_name() {
        let long_name = "B".repeat(200);
        let long_origin = "C".repeat(200);
        let out_spk = WireAudioOutput {
            id: 1,
            name: "Built-in Speakers".into(),
            origin: Some("Intel Audio".into()),
            icon: Some("audio-speakers-symbolic".into()),
            active: true,
        };
        let out_bt_origin = WireAudioOutput {
            id: 2,
            name: "Headphones".into(),
            origin: Some("Sony WH-1000XM5".into()),
            icon: Some("audio-headphones-symbolic".into()),
            active: false,
        };
        let out_bt_name = WireAudioOutput {
            id: 3,
            name: "Galaxy Buds Pro Stereo".into(),
            origin: Some("".into()),
            icon: None,
            active: false,
        };
        let out_dup = WireAudioOutput {
            id: 2,
            name: "Duplicate should be ignored".into(),
            origin: None,
            icon: None,
            active: false,
        };
        let out_long = WireAudioOutput {
            id: 4,
            name: long_name,
            origin: Some(long_origin),
            icon: None,
            active: false,
        };

        // 1. Có AudioState trước rồi mới nhận BluetoothUpdate (is_initial = true) → cập nhật battery & phát UpdateMixerView.
        let (s1, fx1) = SystemState::new().apply(
            SystemEvent::AudioState {
                master: None,
                apps: vec![],
                outputs: vec![out_spk.clone(), out_bt_origin.clone(), out_bt_name.clone(), out_dup, out_long],
            },
            100,
        );
        assert!(matches!(
            fx1.as_slice(),
            [SystemEffect::UpdateMixerView(audio)] if audio.outputs.len() == 4
        ));
        assert_eq!(s1.audio.outputs[3].name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(
            s1.audio.outputs[3].origin.as_ref().map(|s| s.chars().count()),
            Some(MAX_NAME_CHARS)
        );
        assert!(s1.audio.outputs.iter().all(|o| o.battery.is_none()));

        let bt_sony = |connected: bool, battery: Option<u8>| BtDevice {
            path: "/org/bluez/hci0/dev_AA".into(),
            name: "sony wh-1000xm5".into(),
            connected,
            battery,
        };
        let bt_buds = |connected: bool, battery: Option<u8>| BtDevice {
            path: "/org/bluez/hci0/dev_BB".into(),
            name: "Galaxy Buds Pro".into(),
            connected,
            battery,
        };

        let (s2, fx2) = s1.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt_sony(true, Some(85)), bt_buds(true, Some(60))],
                is_initial: true,
            },
            200,
        );
        assert!(matches!(
            fx2.as_slice(),
            [SystemEffect::UpdateMixerView(audio)]
                if audio.outputs[0].battery.is_none()
                    && audio.outputs[1].battery == Some(85)
                    && audio.outputs[2].battery == Some(60)
        ));

        // 2. Chỉ thay đổi % pin BT khi đang kết nối → phát UpdateMixerView (không phát OSD).
        let (s3, fx3) = s2.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt_sony(true, Some(72)), bt_buds(true, Some(60))],
                is_initial: false,
            },
            300,
        );
        assert_eq!(fx3.len(), 1);
        assert!(matches!(
            &fx3[0],
            SystemEffect::UpdateMixerView(audio) if audio.outputs[1].battery == Some(72)
        ));

        // 3. BT ngắt kết nối → battery trở về None, phát UpdateMixerView + OSD Bluetooth.
        let (s4, fx4) = s3.apply(
            SystemEvent::BluetoothUpdate {
                devices: vec![bt_sony(false, Some(72)), bt_buds(true, Some(60))],
                is_initial: false,
            },
            400,
        );
        assert!(fx4.iter().any(|e| matches!(
            e,
            SystemEffect::UpdateMixerView(audio) if audio.outputs[1].battery.is_none()
        )));
        assert!(fx4.iter().any(|e| matches!(
            e,
            SystemEffect::UpdateCollapsedView(OsdDisplay::Bluetooth { connected: false, .. })
        )));

        // 4. AudioState mới đến khi BT buds vẫn đang connected → gắn sẵn battery Some(60).
        let (s5, fx5) = s4.apply(
            SystemEvent::AudioState {
                master: None,
                apps: vec![],
                outputs: vec![out_bt_name],
            },
            500,
        );
        assert_eq!(fx5.len(), 1);
        assert_eq!(s5.audio.outputs[0].battery, Some(60));
    }
}
