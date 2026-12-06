//! Feature `media` (nhạc qua MPRIS2, Mốc 2).
//!
//! Cung cấp màn `View::Music`, ô `HomeSlot::Media` và nội dung dạng thu gọn (`Collapsed`).
//! Toàn bộ logic thuần nằm trong `mpris.rs`, `state.rs`, `gesture.rs`; giao tiếp D-Bus và
//! tải ảnh bìa chạy bất đồng bộ trên GLib main loop trong `service.rs` và `art.rs`.

pub(in crate::feature::media) mod art;
pub(in crate::feature::media) mod gesture;
pub(in crate::feature::media) mod mpris;
pub mod protocol;
pub(in crate::feature::media) mod service;
pub(in crate::feature::media) mod state;
#[cfg(test)]
mod test_player;
pub(in crate::feature::media) mod view;

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;

use self::protocol::{ControlAction, MediaIn};
use self::service::{MediaService, ServiceSink};
use self::state::{MediaEffect, MediaEvent, MediaState, PlayerSnapshot};
use super::{
    ActivityKind, ActivityUpdate, CollapsedParts, Contributions, Feature, FeatureId, FeatureIn,
    FeatureOut, HomeSlot, Ports, ViewTarget,
};
use crate::metrics::View;

/// Tiền tố tên tin của feature: `media.<tên>` (nền chung Q1).
pub const PREFIX: &str = "media";

/// Trạng thái vòng đời hiển thị cho tầng `view/` (bật/tắt timer sóng và tiến độ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::feature::media) struct MediaLifecycle {
    pub visible: bool,
    pub collapsed_active: bool,
    pub music_active: bool,
    pub home_slot_active: bool,
}

type StateListener = Rc<dyn Fn(&PlayerSnapshot)>;
type LifecycleListener = Rc<dyn Fn(MediaLifecycle)>;

struct MediaInner {
    state: MediaState,
    ports: Option<Ports>,
    service: Option<MediaService>,
    lifecycle: MediaLifecycle,
    state_listeners: Vec<StateListener>,
    lifecycle_listeners: Vec<LifecycleListener>,
}

impl Default for MediaInner {
    fn default() -> Self {
        Self {
            state: MediaState::new(),
            ports: None,
            service: None,
            lifecycle: MediaLifecycle::default(),
            state_listeners: Vec::new(),
            lifecycle_listeners: Vec::new(),
        }
    }
}

/// Feature điều khiển và hiển thị trình phát nhạc MPRIS2.
#[derive(Clone, Default)]
pub struct Media {
    inner: Rc<RefCell<MediaInner>>,
}

#[allow(dead_code)] // Các hàm gắn kết cho module view/ (T7–T9) đọc trạng thái và gửi lệnh.
impl Media {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ảnh chụp trạng thái player chính hiện tại cho tầng `view/`.
    pub(in crate::feature::media) fn snapshot(&self) -> PlayerSnapshot {
        self.inner.borrow().state.snapshot()
    }

    /// Trạng thái hiển thị hiện tại cho tầng `view/`.
    pub(in crate::feature::media) fn lifecycle(&self) -> MediaLifecycle {
        self.inner.borrow().lifecycle
    }

    /// Đăng ký callback khi trạng thái player chính thay đổi (dùng cho `view/`).
    pub(in crate::feature::media) fn on_state_change(
        &self,
        cb: impl Fn(&PlayerSnapshot) + 'static,
    ) {
        self.inner
            .borrow_mut()
            .state_listeners
            .push(Rc::new(cb));
    }

    /// Đăng ký callback khi `visible` hoặc `active` của các vùng hiển thị thay đổi.
    pub(in crate::feature::media) fn on_lifecycle_change(
        &self,
        cb: impl Fn(MediaLifecycle) + 'static,
    ) {
        self.inner
            .borrow_mut()
            .lifecycle_listeners
            .push(Rc::new(cb));
    }

    /// Gửi lệnh điều khiển từ giao diện (`view/`) tới player chính qua máy trạng thái.
    pub(in crate::feature::media) fn send_command(&self, action: ControlAction) {
        dispatch_event(&self.inner, MediaEvent::UserControl(action));
    }

    /// Yêu cầu đọc lại `Position` từ D-Bus một lần cho player chính hiện tại (nếu có).
    pub(in crate::feature::media) fn request_position_refresh(&self) {
        let (bus_name, service) = {
            let guard = self.inner.borrow();
            (
                guard.state.primary_bus_name().map(str::to_owned),
                guard.service.clone(),
            )
        };
        if let (Some(bus_name), Some(service)) = (bus_name, service) {
            service.refresh_position(&bus_name);
        }
    }

    /// Xin chuyển sang màn `View::Music` thông qua `Ports::select` (sau khi thả hết `RefCell` borrow).
    pub(in crate::feature::media) fn select_music_view(&self) {
        let ports = self.inner.borrow().ports.clone();
        if let Some(ports) = ports {
            (ports.select)(View::Music);
        }
    }

    /// Xin chuyển sang màn `View::MusicOutput` thông qua `Ports::select` (nút Loa trên `View::Music`, Mốc 3b).
    pub(in crate::feature::media) fn select_music_output_view(&self) {
        let ports = self.inner.borrow().ports.clone();
        if let Some(ports) = ports {
            (ports.select)(View::MusicOutput);
        }
    }
}

impl Feature for Media {
    fn id(&self) -> FeatureId {
        FeatureId::Media
    }

    fn start(&self, ports: Ports) {
        let weak = Rc::downgrade(&self.inner);
        let log_port = Rc::clone(&ports.log);
        {
            let mut guard = self.inner.borrow_mut();
            guard.ports = Some(ports);
            guard.lifecycle.visible = true;
        }

        // Chỉ khởi động dịch vụ D-Bus bất đồng bộ khi thread hiện tại sở hữu thread-default
        // MainContext (production hoặc test có MainLoop). Các test gọi `Feature::start` trên
        // worker thread không có GLib loop vẫn an toàn, không panic.
        if glib::MainContext::ref_thread_default().is_owner() {
            let sink = ServiceSink {
                dispatch: Rc::new(move |event| {
                    if let Some(inner) = weak.upgrade() {
                        dispatch_event(&inner, event);
                    }
                }),
                log: log_port,
            };
            let service = MediaService::start(sink);
            self.inner.borrow_mut().service = Some(service);
        }
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Media(MediaIn::Control(action)) = *msg else {
            return;
        };
        dispatch_event(&self.inner, MediaEvent::UserControl(action));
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
        let (changed, lifecycle, listeners, refresh) = {
            let mut guard = self.inner.borrow_mut();
            let slot = match target {
                ViewTarget::Collapsed => &mut guard.lifecycle.collapsed_active,
                ViewTarget::View(View::Music) => &mut guard.lifecycle.music_active,
                ViewTarget::HomeSlot(HomeSlot::Media) => &mut guard.lifecycle.home_slot_active,
                _ => return,
            };
            if *slot == on {
                return;
            }
            *slot = on;
            let should_refresh = on
                && matches!(
                    target,
                    ViewTarget::View(View::Music) | ViewTarget::HomeSlot(HomeSlot::Media)
                );
            let refresh = if should_refresh {
                guard
                    .state
                    .primary_bus_name()
                    .map(str::to_owned)
                    .zip(guard.service.clone())
            } else {
                None
            };
            (
                true,
                guard.lifecycle,
                guard.lifecycle_listeners.clone(),
                refresh,
            )
        };

        if changed {
            for cb in listeners {
                cb(lifecycle);
            }
        }
        if let Some((bus_name, service)) = refresh {
            service.refresh_position(&bus_name);
        }
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Music],
            home_slots: vec![HomeSlot::Media],
            collapsed: true,
        }
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        match view {
            View::Music => Some(view::music::build(self)),
            _ => None,
        }
    }

    fn build_home_slot(&self, slot: HomeSlot) -> Option<gtk::Widget> {
        match slot {
            HomeSlot::Media => Some(view::home_slot::build(self)),
            _ => None,
        }
    }

    fn build_collapsed(&self) -> Option<CollapsedParts> {
        Some(view::collapsed::build(self))
    }
}

fn dispatch_event(inner: &Rc<RefCell<MediaInner>>, event: MediaEvent) {
    let now = now_ms();
    // Thả toàn bộ RefCell borrow trước khi gọi bất kỳ closure `Ports` hoặc `view/` listener nào
    // để tránh `BorrowMutError` khi `(ports.activity)` / `(ports.select)` kích hoạt đồng bộ `set_active`.
    let (effects, snapshot, ports, service, listeners) = {
        let mut guard = inner.borrow_mut();
        let prev = std::mem::take(&mut guard.state);
        let (next, effects) = prev.apply(event, now);
        let snapshot = next.snapshot();
        guard.state = next;
        let state_changed = effects
            .iter()
            .any(|e| matches!(e, MediaEffect::SendState(_)));
        let listeners = if state_changed {
            guard.state_listeners.clone()
        } else {
            Vec::new()
        };
        (
            effects,
            snapshot,
            guard.ports.clone(),
            guard.service.clone(),
            listeners,
        )
    };

    for effect in effects {
        match effect {
            MediaEffect::SendState(out) => {
                if let Some(ref p) = ports {
                    (p.send)(FeatureOut::Media(out));
                }
            }
            MediaEffect::SetActivity(on) => {
                if let Some(ref p) = ports {
                    (p.activity)(ActivityUpdate {
                        on,
                        kind: ActivityKind::Long,
                    });
                }
            }
            MediaEffect::CallPlayer { bus_name, command } => {
                if let Some(ref svc) = service {
                    svc.call_player(&bus_name, command);
                }
            }
            MediaEffect::RefreshPosition { bus_name } => {
                if let Some(ref svc) = service {
                    svc.refresh_position(&bus_name);
                }
            }
            MediaEffect::FetchArt { id, url } => {
                if let Some(ref svc) = service {
                    svc.fetch_art(id, url);
                }
            }
            MediaEffect::CancelArt => {
                if let Some(ref svc) = service {
                    svc.cancel_art();
                }
            }
        }
    }

    for cb in listeners {
        cb(&snapshot);
    }
}

fn now_ms() -> u64 {
    u64::try_from(glib::monotonic_time() / 1000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::media::mpris::{CanControls, MprisPlayerProps, MprisTrack, PlaybackStatus};

    #[test]
    fn lifecycle_and_contributions_are_safe_without_gtk_init() {
        let media = Media::new();
        let contrib = media.contributions();
        assert_eq!(contrib.views, vec![View::Music]);
        assert_eq!(contrib.home_slots, vec![HomeSlot::Media]);
        assert!(contrib.collapsed);
        assert_eq!(media.collapsed_width(), None);
        assert!(media.build_collapsed_bar().is_none());

        // Kiểm tra re-entrancy: gọi `set_active` từ bên trong `(ports.activity)` không gây BorrowMutError.
        let inner_ref = Rc::downgrade(&media.inner);
        let selected = Rc::new(RefCell::new(Vec::new()));
        let sel_cb = Rc::clone(&selected);
        media.start(Ports {
            send: Rc::new(|_| {}),
            log: Rc::new(|_, _| {}),
            activity: Rc::new(move |u| {
                if u.on
                    && let Some(inner) = inner_ref.upgrade()
                {
                    // Đọc lại snapshot ngay bên trong callback ports.activity để chắc chắn không còn borrow.
                    let _ = inner.borrow().state.snapshot();
                }
            }),
            select: Rc::new(move |v| sel_cb.borrow_mut().push(v)),
        });

        media.select_music_view();
        media.select_music_output_view();
        assert_eq!(*selected.borrow(), vec![View::Music, View::MusicOutput]);

        let states_seen = Rc::new(RefCell::new(Vec::new()));
        let s_cb = Rc::clone(&states_seen);
        media.on_state_change(move |snap| s_cb.borrow_mut().push(snap.title.clone()));

        dispatch_event(
            &media.inner,
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.test".into(),
                props: MprisPlayerProps {
                    status: PlaybackStatus::Playing,
                    track: MprisTrack {
                        title: "Bài Re-entrancy".into(),
                        ..Default::default()
                    },
                    can: CanControls::default(),
                    ..Default::default()
                },
            },
        );
        assert_eq!(*states_seen.borrow(), vec!["Bài Re-entrancy"]);

        media.set_active(ViewTarget::View(View::Music), true);
        media.set_active(ViewTarget::HomeSlot(HomeSlot::Media), true);
        media.set_active(ViewTarget::Collapsed, true);
        media.set_visible(false);
        let lc = media.lifecycle();
        assert!(!lc.visible && lc.music_active && lc.home_slot_active && lc.collapsed_active);

        // Các nhánh no-op và widget không thuộc quyền sở hữu của media.
        let lc_events = Rc::new(RefCell::new(0usize));
        let lc_cb = Rc::clone(&lc_events);
        media.on_lifecycle_change(move |_| *lc_cb.borrow_mut() += 1);
        media.set_visible(false); // trùng giá trị → không gọi lại listener
        media.set_active(ViewTarget::View(View::Home), true); // không thuộc media
        media.set_active(ViewTarget::Collapsed, true); // trùng giá trị
        assert_eq!(*lc_events.borrow(), 0);
        media.set_visible(true);
        assert_eq!(*lc_events.borrow(), 1);

        assert!(media.build_view(View::Home).is_none());
        assert!(media.build_home_slot(HomeSlot::Timer).is_none());
        media.request_position_refresh();
        media.send_command(ControlAction::Next);

        media.on_message(&FeatureIn::Media(MediaIn::Control(ControlAction::PlayPause)));
        media.on_message(&FeatureIn::Test {
            to: FeatureId::Media,
            n: 1,
        });
    }
}
