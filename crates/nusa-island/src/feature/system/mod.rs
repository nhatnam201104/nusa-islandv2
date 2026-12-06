//! Feature `system` (hệ thống, OSD, bộ trộn âm thanh và đồng hồ CPU/RAM — Mốc 3).
//!
//! Tuân thủ quy tắc tái nhập (`SPEC §2.1`): luôn thả mọi borrow `RefCell` trước khi gọi
//! bất kỳ closure nào trên [`Ports`] hoặc observer giao diện; không chạm GTK/GDK trong
//! [`System::new`], [`System::contributions`], [`System::collapsed_width`], [`System::start`]
//! hoặc [`System::on_message`].

pub mod meters;
pub mod protocol;
mod service;
mod state;
mod view;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gtk::glib;

#[allow(unused_imports)]
pub(super) use self::meters::{CPU_SAMPLES, MetersSnapshot, RAM_SAMPLES};
#[allow(unused_imports)]
pub(super) use self::protocol::{AudioCmd, OsdKind, SystemIn, SystemOut};
use self::service::SystemService;
#[allow(unused_imports)]
pub(super) use self::state::{
    AudioNode, AudioOutput, AudioState, OsdDisplay, SystemEffect, SystemEvent, SystemState,
};
use super::{Contributions, Feature, FeatureId, FeatureIn, FeatureOut, HomeSlot, Ports, ViewTarget};
use crate::metrics::View;
use crate::protocol::LogLevel;

/// Tiền tố tên tin của feature: `system.<tên>` (nền chung Q1).
pub const PREFIX: &str = "system";

type OsdObserver = Rc<dyn Fn(&OsdDisplay)>;
type MixerObserver = Rc<dyn Fn(&AudioState)>;
type MetersObserver = Rc<dyn Fn(&MetersSnapshot)>;

#[derive(Default)]
struct CoreState {
    state: SystemState,
    ports: Option<Ports>,
    visible: bool,
    meters_active: bool,
    osd_observers: Vec<OsdObserver>,
    mixer_observers: Vec<MixerObserver>,
    meters_observers: Vec<MetersObserver>,
}

struct SystemCore {
    inner: RefCell<CoreState>,
    service: RefCell<Option<Rc<SystemService>>>,
}

impl Default for SystemCore {
    fn default() -> Self {
        Self {
            inner: RefCell::new(CoreState {
                state: SystemState::new(),
                visible: true,
                ..CoreState::default()
            }),
            service: RefCell::new(None),
        }
    }
}

/// Tay cầm nhẹ cho các widget `view/` (M3-T5..T7) đọc snapshot và gửi lệnh âm thanh.
#[derive(Clone)]
pub(super) struct SystemHandle {
    core: Rc<SystemCore>,
}

impl SystemHandle {
    pub(super) fn current_osd(&self) -> Option<OsdDisplay> {
        self.core.inner.borrow().state.active_osd.clone()
    }

    pub(super) fn current_audio(&self) -> AudioState {
        self.core.inner.borrow().state.audio.clone()
    }

    pub(super) fn current_meters(&self) -> MetersSnapshot {
        self.core.inner.borrow().state.meters_snapshot()
    }

    pub(super) fn subscribe_osd(&self, cb: OsdObserver) {
        self.core.inner.borrow_mut().osd_observers.push(cb);
    }

    pub(super) fn subscribe_mixer(&self, cb: MixerObserver) {
        self.core.inner.borrow_mut().mixer_observers.push(cb);
    }

    pub(super) fn subscribe_meters(&self, cb: MetersObserver) {
        self.core.inner.borrow_mut().meters_observers.push(cb);
    }

    pub(super) fn send_audio_cmd(&self, cmd: SystemOut) {
        apply_event(&self.core, SystemEvent::UserAudioCmd(cmd));
    }

    pub(super) fn select_music_view(&self) {
        let ports = { self.core.inner.borrow().ports.clone() };
        if let Some(p) = ports {
            (p.select)(View::Music);
        }
    }
}

/// Feature `system` đăng ký trong [`super::registry`].
pub struct System {
    core: Rc<SystemCore>,
}

impl Default for System {
    fn default() -> Self {
        Self::new()
    }
}

impl System {
    pub fn new() -> Self {
        Self {
            core: Rc::new(SystemCore::default()),
        }
    }

    /// Trả tay cầm view-model cho lớp giao diện `view/`.
    pub(super) fn handle(&self) -> SystemHandle {
        SystemHandle {
            core: Rc::clone(&self.core),
        }
    }
}

impl Feature for System {
    fn id(&self) -> FeatureId {
        FeatureId::System
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::MusicOutput],
            home_slots: vec![HomeSlot::Mixer, HomeSlot::Meters],
            collapsed: true,
        }
    }

    fn collapsed_width(&self) -> Option<f64> {
        Some(crate::metrics::OSD_COLLAPSED_WIDTH)
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        match view {
            View::MusicOutput => Some(view::build_music_output(self.handle())),
            _ => None,
        }
    }

    fn build_collapsed_bar(&self) -> Option<gtk::Widget> {
        Some(view::build_collapsed_bar(self.handle()))
    }

    fn build_home_slot(&self, slot: HomeSlot) -> Option<gtk::Widget> {
        view::build_home_slot(slot, self.handle())
    }

    fn start(&self, ports: Ports) {
        let (visible, meters_active) = {
            let mut inner = self.core.inner.borrow_mut();
            inner.ports = Some(ports);
            (inner.visible, inner.meters_active)
        };
        if self.core.service.borrow().is_some() {
            return;
        }
        let weak_event: Weak<SystemCore> = Rc::downgrade(&self.core);
        let weak_log: Weak<SystemCore> = Rc::downgrade(&self.core);
        let svc = Rc::new(SystemService::start(
            Rc::new(move |ev| {
                if let Some(core) = weak_event.upgrade() {
                    apply_event(&core, ev);
                }
            }),
            Rc::new(move |level, msg| {
                if let Some(core) = weak_log.upgrade() {
                    emit_log(&core, level, msg);
                }
            }),
        ));
        svc.set_visible(visible);
        svc.set_meters_active(meters_active);
        self.core.service.replace(Some(svc));
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::System(sys_msg) = msg else {
            return;
        };
        let event = match sys_msg {
            SystemIn::Osd {
                kind,
                level,
                muted,
                icon,
                label,
            } => SystemEvent::Osd {
                kind: *kind,
                level: *level,
                muted: *muted,
                icon: icon.clone(),
                label: label.clone(),
            },
            SystemIn::AudioState {
                master,
                apps,
                outputs,
            } => SystemEvent::AudioState {
                master: master.clone(),
                apps: apps.clone(),
                outputs: outputs.clone(),
            },
        };
        apply_event(&self.core, event);
    }

    fn set_visible(&self, on: bool) {
        {
            self.core.inner.borrow_mut().visible = on;
        }
        let svc = self.core.service.borrow().clone();
        if let Some(svc) = svc {
            svc.set_visible(on);
        }
    }

    fn set_active(&self, target: ViewTarget, on: bool) {
        if target != ViewTarget::HomeSlot(HomeSlot::Meters) {
            return;
        }
        {
            self.core.inner.borrow_mut().meters_active = on;
        }
        let svc = self.core.service.borrow().clone();
        if let Some(svc) = svc {
            svc.set_meters_active(on);
        }
    }
}

fn apply_event(core: &Rc<SystemCore>, event: SystemEvent) {
    let now = now_ms();
    let (effects, ports) = {
        let mut inner = core.inner.borrow_mut();
        let prev = std::mem::take(&mut inner.state);
        let (next, effects) = prev.apply(event, now);
        inner.state = next;
        (effects, inner.ports.clone())
    };
    dispatch_effects(core, effects, ports.as_ref());
}

fn dispatch_effects(core: &Rc<SystemCore>, effects: Vec<SystemEffect>, ports: Option<&Ports>) {
    for fx in effects {
        match fx {
            SystemEffect::Send(out) => {
                if let Some(p) = ports {
                    (p.send)(FeatureOut::System(out));
                }
            }
            SystemEffect::Activity(update) => {
                if let Some(p) = ports {
                    (p.activity)(update);
                }
            }
            SystemEffect::UpdateCollapsedView(display) => {
                let observers = { core.inner.borrow().osd_observers.clone() };
                for obs in observers {
                    obs(&display);
                }
            }
            SystemEffect::UpdateMixerView(audio) => {
                let observers = { core.inner.borrow().mixer_observers.clone() };
                for obs in observers {
                    obs(&audio);
                }
            }
            SystemEffect::UpdateMetersView(snap) => {
                let observers = { core.inner.borrow().meters_observers.clone() };
                for obs in observers {
                    obs(&snap);
                }
            }
        }
    }
}

fn emit_log(core: &Rc<SystemCore>, level: LogLevel, msg: String) {
    let ports = { core.inner.borrow().ports.clone() };
    if let Some(p) = ports {
        (p.log)(level, msg);
    }
}

fn now_ms() -> u64 {
    u64::try_from(glib::monotonic_time() / 1000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::ActivityKind;
    use crate::feature::system::protocol::{AudioNode as WireAudioNode, AudioOutput as WireAudioOutput};

    struct TestPorts {
        ports: Ports,
        sent: Rc<RefCell<Vec<FeatureOut>>>,
        acts: Rc<RefCell<Vec<crate::feature::ActivityUpdate>>>,
    }

    fn test_ports() -> TestPorts {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let acts = Rc::new(RefCell::new(Vec::new()));
        let (sent_c, acts_c) = (Rc::clone(&sent), Rc::clone(&acts));
        let ports = Ports {
            send: Rc::new(move |msg| sent_c.borrow_mut().push(msg)),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(move |u| acts_c.borrow_mut().push(u)),
            select: Rc::new(|_| {}),
        };
        TestPorts { ports, sent, acts }
    }

    #[test]
    fn contributions_and_collapsed_width_match_spec() {
        let sys = System::new();
        let c = sys.contributions();
        assert_eq!(c.views, vec![View::MusicOutput]);
        assert_eq!(c.home_slots, vec![HomeSlot::Mixer, HomeSlot::Meters]);
        assert!(c.collapsed);
        assert_eq!(sys.collapsed_width(), Some(crate::metrics::OSD_COLLAPSED_WIDTH));
    }

    #[test]
    fn reentrant_ports_and_observers_do_not_borrow_panic() {
        let sys = System::new();
        let handle = sys.handle();
        let handle_obs = handle.clone();
        let TestPorts { ports, sent, acts } = test_ports();
        let sys_rc = Rc::new(sys);
        let sys_in_port = Rc::clone(&sys_rc);

        let selected = Rc::new(RefCell::new(Vec::new()));
        let selected_c = Rc::clone(&selected);
        let handle_sel = handle.clone();

        // Giả lập Ports::activity và Ports::select gọi ngược lại vào System (tương tự Controller).
        let reentrant_ports = Ports {
            send: ports.send,
            log: ports.log,
            activity: Rc::new(move |u| {
                acts.borrow_mut().push(u);
                sys_in_port.set_visible(true);
                let _ = handle_obs.current_osd();
            }),
            select: Rc::new(move |v| {
                selected_c.borrow_mut().push(v);
                let _ = handle_sel.current_audio();
            }),
        };
        sys_rc.start(reentrant_ports);

        let seen_osd = Rc::new(RefCell::new(None));
        let seen_osd_c = Rc::clone(&seen_osd);
        let handle_obs2 = handle.clone();
        handle.subscribe_osd(Rc::new(move |d| {
            *seen_osd_c.borrow_mut() = Some(d.clone());
            // Đọc lại snapshot từ observer cũng không bị BorrowMutError.
            assert!(handle_obs2.current_osd().is_some());
        }));

        let seen_audio = Rc::new(RefCell::new(None));
        let seen_audio_c = Rc::clone(&seen_audio);
        handle.subscribe_mixer(Rc::new(move |a| {
            *seen_audio_c.borrow_mut() = Some(a.clone());
        }));

        let seen_meters = Rc::new(RefCell::new(None));
        let seen_meters_c = Rc::clone(&seen_meters);
        handle.subscribe_meters(Rc::new(move |m| {
            *seen_meters_c.borrow_mut() = Some(m.clone());
        }));

        sys_rc.on_message(&FeatureIn::System(SystemIn::Osd {
            kind: OsdKind::Volume,
            level: 0.5,
            muted: false,
            icon: None,
            label: None,
        }));
        assert!(seen_osd.borrow().is_some());

        sys_rc.on_message(&FeatureIn::System(SystemIn::AudioState {
            master: Some(WireAudioNode {
                id: 1,
                name: "Speakers".into(),
                volume: 0.5,
                muted: false,
                icon: None,
            }),
            apps: vec![],
            outputs: vec![WireAudioOutput {
                id: 1,
                name: "Speakers".into(),
                origin: Some("Built-in".into()),
                icon: Some("audio-speakers-symbolic".into()),
                active: true,
            }],
        }));
        assert!(seen_audio.borrow().is_some());
        assert_eq!(handle.current_audio().outputs.len(), 1);

        handle.select_music_view();
        assert_eq!(*selected.borrow(), vec![View::Music]);

        // Kích hoạt Meters → lấy mẫu ngay 1 lần và không panic; tắt ngay để không rò timer.
        sys_rc.set_active(ViewTarget::HomeSlot(HomeSlot::Meters), true);
        assert!(seen_meters.borrow().is_some());
        sys_rc.set_active(ViewTarget::HomeSlot(HomeSlot::Meters), false);

        handle.send_audio_cmd(SystemOut::set_mute(true));
        assert_eq!(
            *sent.borrow(),
            vec![FeatureOut::System(SystemOut::set_mute(true))]
        );
        assert_eq!(handle.current_meters().cpu_samples.len(), CPU_SAMPLES);
        assert_eq!(handle.current_audio().master.as_ref().map(|m| m.id), Some(1));
        assert_eq!(
            handle.current_osd(),
            Some(OsdDisplay::Level {
                kind: OsdKind::Volume,
                level: 0.5,
                muted: false,
                icon: None,
                label: None,
            })
        );
        let _ = ActivityKind::Short { ms: 1500 };
    }
}
