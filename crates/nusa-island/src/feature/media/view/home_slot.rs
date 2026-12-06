//! Ô Media `HomeSlot::Media` trên màn home (`280 × 183` @ 1,25×, Mốc 2, T9).
//!
//! Toạ độ quy đổi theo tỷ lệ `PT_SCALE = 1,25` từ `spikes/notch-window/extension/nook/views/home.py`:
//! ảnh bìa `106 × 106` ở `(15, 47.5)`, bấm ảnh bìa chuyển sang `View::Music` qua `Ports::select`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use super::super::gesture::ScrollAccumulator;
use super::super::mpris::PlaybackStatus;
use super::super::protocol::ControlAction;
use super::super::state::PlayerSnapshot;
use super::super::{Media, MediaLifecycle, now_ms};
use super::music::timeline_display;
use super::parts::{
    ArtWidget, IconActionButton, ProgressWidget, can_toggle_playback, make_label, place,
    place_center, place_text,
};
use super::{CSS_ROOT, attach_scroll_controller, ensure_css};
use crate::feature::HomeSlot;
use crate::layout;
use crate::metrics::{pt, pt_f32, pt_i32};

const ART_SIZE: i32 = pt_i32(85.0);
const ART_RADIUS_RATIO: f64 = 0.12;
const TRANSPORT_Y: f64 = pt(90.0);
const TIMELINE_Y: f64 = pt(115.0);
const TICK_INTERVAL_MS: u64 = 1000;

/// Dữ liệu hiển thị thuần cho `HomeSlot::Media`, tách khỏi GTK để unit test đầy đủ.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct HomeSlotViewModel {
    pub title: String,
    pub artist: String,
    pub art_path: Option<String>,
    pub play_icon: &'static str,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub show_timeline: bool,
    pub elapsed: String,
    pub remaining: String,
    pub ratio: f64,
}

impl HomeSlotViewModel {
    pub(super) fn from_snapshot(snap: &PlayerSnapshot, now_ms: u64) -> Self {
        let (elapsed, remaining, ratio, show_timeline) = timeline_display(snap, now_ms);
        if !snap.has_player {
            return Self {
                title: snap.title.clone(),
                artist: snap.artist.clone(),
                art_path: None,
                play_icon: "media-playback-start-symbolic",
                can_play_pause: false,
                can_prev: false,
                can_next: false,
                show_timeline,
                elapsed,
                remaining,
                ratio,
            };
        }
        Self {
            title: snap.title.clone(),
            artist: snap.artist.clone(),
            art_path: snap.art_path.clone(),
            play_icon: if snap.status == PlaybackStatus::Playing {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            },
            can_play_pause: can_toggle_playback(snap),
            can_prev: snap.can.prev,
            can_next: snap.can.next,
            show_timeline,
            elapsed,
            remaining,
            ratio,
        }
    }
}

/// Timer 1 Hz của `HomeSlot::Media` chỉ chạy khi ô đang hiện, layer hiện và đang `Playing`.
pub(super) fn should_run_home_timer(snap: &PlayerSnapshot, lifecycle: MediaLifecycle) -> bool {
    lifecycle.home_slot_active
        && lifecycle.visible
        && snap.has_player
        && snap.status == PlaybackStatus::Playing
}

/// Dựng widget ô Media trên màn home (`280 × 183`).
pub(in crate::feature::media) fn build(media: &Media) -> gtk::Widget {
    let size = layout::home_slot_size(HomeSlot::Media);
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    // Ảnh bìa `106 × 106` tại `(15, 47.5)`: luôn bấm được (kể cả trạng thái trống Q7) để mở `View::Music`.
    let art = ArtWidget::new(ART_SIZE, ART_RADIUS_RATIO);
    art.set_cursor_from_name(Some("pointer"));
    let click_art = gtk::GestureClick::new();
    {
        let media = media.clone();
        click_art.connect_released(move |_, _, _, _| {
            media.select_music_view();
        });
    }
    art.add_controller(click_art);
    place(
        &fixed,
        &art,
        pt(12.0),
        pt(38.0),
        Some(f64::from(ART_SIZE)),
        Some(f64::from(ART_SIZE)),
    );

    let title = make_label("", &["t13", "w7"], 0.5, true);
    place_text(&fixed, &title, pt(107.0), pt(55.0), pt(112.0), pt(17.0));

    let artist = make_label("", &["t12", "w5", "dim"], 0.5, true);
    place_text(&fixed, &artist, pt(107.0), pt(69.0), pt(112.0), pt(15.0));

    // Cụm điều khiển: size 23, vùng bấm 35 × 30 tại `cy = 112.5`.
    let transport_icon_px = pt_i32(18.0);
    let prev_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-backward-symbolic", transport_icon_px, move || {
            media.send_command(ControlAction::Prev);
        })
    };
    place_center(&fixed, prev_btn.widget(), pt(122.0), TRANSPORT_Y, pt(28.0), pt(24.0));

    let play_btn = {
        let media = media.clone();
        IconActionButton::new("media-playback-start-symbolic", transport_icon_px, move || {
            media.send_command(ControlAction::PlayPause);
        })
    };
    place_center(&fixed, play_btn.widget(), pt(162.0), TRANSPORT_Y, pt(28.0), pt(24.0));

    let next_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-forward-symbolic", transport_icon_px, move || {
            media.send_command(ControlAction::Next);
        })
    };
    place_center(&fixed, next_btn.widget(), pt(200.0), TRANSPORT_Y, pt(28.0), pt(24.0));

    // Dòng thời gian theo tỷ lệ 1,25×.
    let elapsed = make_label("", &["t9", "w5", "dim"], 0.0, false);
    place_text(&fixed, &elapsed, pt(111.0), TIMELINE_Y, pt(26.0), pt(12.0));

    let progress = ProgressWidget::new(pt_i32(39.0), pt_i32(4.0), pt_f32(4.0));
    place(&fixed, &progress, pt(141.0), pt(113.0), None, None);

    let remaining = make_label("", &["t9", "w5", "dim"], 1.0, false);
    place_text(&fixed, &remaining, pt(183.0), TIMELINE_Y, pt(32.0), pt(12.0));

    let update_timeline = {
        let elapsed = elapsed.clone();
        let remaining = remaining.clone();
        let progress = progress.clone();
        move |snap: &PlayerSnapshot| {
            let (el_s, rem_s, ratio, visible) = timeline_display(snap, now_ms());
            elapsed.set_text(&el_s);
            remaining.set_text(&rem_s);
            progress.set_ratio(ratio);
            progress.set_visible(visible);
        }
    };

    let render_all = {
        let art = art.clone();
        let title = title.clone();
        let artist = artist.clone();
        let prev_btn = prev_btn.clone();
        let play_btn = play_btn.clone();
        let next_btn = next_btn.clone();
        let update_timeline = update_timeline.clone();
        move |snap: &PlayerSnapshot| {
            let vm = HomeSlotViewModel::from_snapshot(snap, now_ms());
            art.set_art_path(vm.art_path.as_deref());
            title.set_text(&vm.title);
            artist.set_text(&vm.artist);

            if snap.has_player {
                prev_btn.clear_dim();
                play_btn.clear_dim();
                next_btn.clear_dim();
            }
            prev_btn.set_enabled(vm.can_prev);
            play_btn.set_icon_name(vm.play_icon);
            play_btn.set_enabled(vm.can_play_pause);
            next_btn.set_enabled(vm.can_next);

            update_timeline(snap);
        }
    };

    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let sync_timer = {
        let media = media.clone();
        let timer = Rc::clone(&timer);
        let fixed_weak = fixed.downgrade();
        let update_timeline = update_timeline.clone();
        Rc::new(move || {
            let Some(_fixed) = fixed_weak.upgrade() else {
                if let Some(id) = timer.borrow_mut().take() {
                    id.remove();
                }
                return;
            };
            let lc = media.lifecycle();
            let snap = media.snapshot();
            let should_run = should_run_home_timer(&snap, lc);
            if should_run {
                if timer.borrow().is_none() {
                    let media_tick = media.clone();
                    let fixed_tick = fixed_weak.clone();
                    let timer_tick = Rc::clone(&timer);
                    let update_tick = update_timeline.clone();
                    let id = glib::timeout_add_local(
                        Duration::from_millis(TICK_INTERVAL_MS),
                        move || {
                            if fixed_tick.upgrade().is_none() {
                                timer_tick.borrow_mut().take();
                                return glib::ControlFlow::Break;
                            }
                            update_tick(&media_tick.snapshot());
                            glib::ControlFlow::Continue
                        },
                    );
                    *timer.borrow_mut() = Some(id);
                }
            } else if let Some(id) = timer.borrow_mut().take() {
                id.remove();
            }
        })
    };

    let timer_destroy = Rc::clone(&timer);
    fixed.connect_destroy(move |_| {
        if let Some(id) = timer_destroy.borrow_mut().take() {
            id.remove();
        }
    });

    let fixed_weak_state = fixed.downgrade();
    let render_on_state = render_all.clone();
    let sync_on_state = Rc::clone(&sync_timer);
    media.on_state_change(move |snap| {
        if fixed_weak_state.upgrade().is_none() {
            return;
        }
        render_on_state(snap);
        sync_on_state();
    });

    let fixed_weak_lc = fixed.downgrade();
    let sync_on_lc = Rc::clone(&sync_timer);
    let update_on_lc = update_timeline.clone();
    let media_lc = media.clone();
    media.on_lifecycle_change(move |_| {
        if fixed_weak_lc.upgrade().is_none() {
            return;
        }
        update_on_lc(&media_lc.snapshot());
        sync_on_lc();
    });

    render_all(&media.snapshot());
    sync_timer();

    let scroll_acc = Rc::new(RefCell::new(ScrollAccumulator::new()));
    attach_scroll_controller(&fixed, media.clone(), scroll_acc, false);

    fixed.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::media::mpris::CanControls;

    #[test]
    fn home_slot_view_model_handles_empty_and_active_states() {
        let empty = HomeSlotViewModel::from_snapshot(&PlayerSnapshot::default(), 5000);
        assert_eq!(empty.title, "Không có gì đang phát");
        assert_eq!(empty.artist, "");
        assert!(!empty.can_play_pause && !empty.can_prev && !empty.can_next);
        assert!(!empty.show_timeline);

        let snap = PlayerSnapshot {
            has_player: true,
            player_name: Some("nusatest".into()),
            status: PlaybackStatus::Playing,
            title: "Bài Home".into(),
            artist: "Ca Sĩ".into(),
            album: String::new(),
            art_path: Some("/tmp/cover.png".into()),
            length_ms: Some(100_000),
            position_ms: 20_000,
            at_ms: 1000,
            rate: 1.0,
            can: CanControls {
                play: true,
                pause: true,
                next: true,
                prev: true,
                seek: false,
                shuffle: false,
            },
            shuffle: false,
        };
        let vm = HomeSlotViewModel::from_snapshot(&snap, 6000);
        assert_eq!(vm.play_icon, "media-playback-pause-symbolic");
        assert!(vm.can_play_pause && vm.can_prev && vm.can_next);
        assert_eq!(vm.elapsed, "0:25");
        assert_eq!(vm.remaining, "-1:15");
        assert!((vm.ratio - 0.25).abs() < 1e-6);

        let lc_on = MediaLifecycle {
            visible: true,
            home_slot_active: true,
            ..MediaLifecycle::default()
        };
        assert!(should_run_home_timer(&snap, lc_on));
        assert!(!should_run_home_timer(
            &snap,
            MediaLifecycle {
                home_slot_active: false,
                ..lc_on
            }
        ));
        assert!(!should_run_home_timer(
            &PlayerSnapshot::default(),
            lc_on
        ));
    }
}
