//! Ô Media `HomeSlot::Media` trên màn home (`224 × 146`, Mốc 2, T9).
//!
//! Toạ độ khớp tuyệt đối `spikes/notch-window/extension/nook/views/home.py::_media`:
//! ảnh bìa `85 × 85` ở `(12, 38)`, bấm ảnh bìa chuyển sang `View::Music` qua `Ports::select`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use super::super::gesture::ScrollAccumulator;
use super::super::mpris::PlaybackStatus;
use super::super::protocol::ControlAction;
use super::super::state::PlayerSnapshot;
use super::super::{Media, now_ms};
use super::parts::{
    ArtWidget, IconActionButton, ProgressWidget, can_toggle_playback, format_timeline, make_label,
    place, place_center, place_text,
};
use super::{CSS_ROOT, attach_scroll_controller, ensure_css};
use crate::feature::HomeSlot;
use crate::layout;

const ART_SIZE: i32 = 85;
const ART_RADIUS_RATIO: f64 = 0.12;
const TRANSPORT_Y: f64 = 90.0;
const TIMELINE_Y: f64 = 115.0;
const TICK_INTERVAL_MS: u64 = 1000;

/// Dựng widget ô Media trên màn home (`224 × 146`).
pub(in crate::feature::media) fn build(media: &Media) -> gtk::Widget {
    let rect = layout::home_slot_rect(HomeSlot::Media);
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(rect.w as i32, rect.h as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    // Ảnh bìa `85 × 85` tại `(12, 38)`: luôn bấm được (kể cả trạng thái trống Q7) để mở `View::Music`.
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
    place(&fixed, &art, 12.0, 38.0, None, None);

    let title = make_label("", &["t13", "w7"], 0.5, true);
    place_text(&fixed, &title, 107.0, 55.0, 112.0, 17.0);

    let artist = make_label("", &["t12", "w5", "dim"], 0.5, true);
    place_text(&fixed, &artist, 107.0, 69.0, 112.0, 15.0);

    // Cụm điều khiển: size 18, vùng bấm 28 × 24 tại `cy = 90`.
    let prev_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-backward-symbolic", 18, move || {
            media.send_command(ControlAction::Prev);
        })
    };
    place_center(&fixed, prev_btn.widget(), 122.0, TRANSPORT_Y, 28.0, 24.0);

    let play_btn = {
        let media = media.clone();
        IconActionButton::new("media-playback-start-symbolic", 18, move || {
            media.send_command(ControlAction::PlayPause);
        })
    };
    place_center(&fixed, play_btn.widget(), 162.0, TRANSPORT_Y, 28.0, 24.0);

    let next_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-forward-symbolic", 18, move || {
            media.send_command(ControlAction::Next);
        })
    };
    place_center(&fixed, next_btn.widget(), 200.0, TRANSPORT_Y, 28.0, 24.0);

    // Dòng thời gian: elapsed `x=111, w=26, h=12`; progress `39 × 4` ở `(141, 113)`; remaining `x=183, w=32, h=12`.
    let elapsed = make_label("", &["t9", "w5", "dim"], 0.0, false);
    place_text(&fixed, &elapsed, 111.0, TIMELINE_Y, 26.0, 12.0);

    let progress = ProgressWidget::new(39, 4, 4.0);
    place(&fixed, &progress, 141.0, 113.0, None, None);

    let remaining = make_label("", &["t9", "w5", "dim"], 1.0, false);
    place_text(&fixed, &remaining, 183.0, TIMELINE_Y, 32.0, 12.0);

    let update_timeline = {
        let elapsed = elapsed.clone();
        let remaining = remaining.clone();
        let progress = progress.clone();
        move |snap: &PlayerSnapshot| {
            if snap.has_player && snap.length_ms.is_some() {
                let pos = snap.position_at(now_ms());
                let (el_s, rem_s, ratio) = format_timeline(pos, snap.length_ms);
                elapsed.set_text(&el_s);
                remaining.set_text(&rem_s);
                progress.set_ratio(ratio);
                progress.set_visible(true);
            } else {
                elapsed.set_text("");
                remaining.set_text("");
                progress.set_ratio(0.0);
                progress.set_visible(false);
            }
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
            art.set_art_path(snap.art_path.as_deref());
            title.set_text(&snap.title);
            artist.set_text(&snap.artist);

            if !snap.has_player {
                prev_btn.set_enabled(false);
                play_btn.set_icon_name("media-playback-start-symbolic");
                play_btn.set_enabled(false);
                next_btn.set_enabled(false);
            } else {
                prev_btn.clear_dim();
                prev_btn.set_enabled(snap.can.prev);
                play_btn.clear_dim();
                play_btn.set_icon_name(if snap.status == PlaybackStatus::Playing {
                    "media-playback-pause-symbolic"
                } else {
                    "media-playback-start-symbolic"
                });
                play_btn.set_enabled(can_toggle_playback(snap));
                next_btn.clear_dim();
                next_btn.set_enabled(snap.can.next);
            }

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
            let should_run = lc.home_slot_active
                && lc.visible
                && snap.has_player
                && snap.status == PlaybackStatus::Playing;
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
