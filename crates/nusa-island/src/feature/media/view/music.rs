//! Màn nhạc đầy đủ `View::Music` (`365 × 193`, Mốc 2, T8).
//!
//! Toạ độ khớp tuyệt đối `spikes/notch-window/extension/nook/views/music.py::_full_player`,
//! bỏ huy hiệu "HQ", nút lời bài hát và nút loa ngoài phạm vi (§2).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};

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
use crate::metrics::View;

const ART_SIZE: i32 = 54;
const ART_RADIUS_RATIO: f64 = 0.13;
const PROGRESS_W: f64 = 267.0;
const PROGRESS_BAR_H: f32 = 6.0;
const PROGRESS_HIT_H: i32 = 14;
const CONTROLS_Y: f64 = 153.0;
const TIMELINE_Y: f64 = 114.5;
const TICK_INTERVAL_MS: u64 = 1000;

struct SeekState {
    enabled: bool,
    length_ms: Option<u64>,
    dragging: bool,
    drag_start_x: f64,
}

/// Dựng widget màn `View::Music` (`365 × 193`).
pub(in crate::feature::media) fn build(media: &Media) -> gtk::Widget {
    let size = View::Music.size();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    let art = ArtWidget::new(ART_SIZE, ART_RADIUS_RATIO);
    place(&fixed, &art, 10.0, 42.0, None, None);

    let title = make_label("", &["t15", "w7"], 0.0, true);
    place_text(&fixed, &title, 75.0, 61.0, 270.0, 20.0);

    let artist = make_label("", &["t14", "w5", "dim"], 0.0, true);
    place_text(&fixed, &artist, 75.0, 81.0, 270.0, 20.0);

    let elapsed = make_label("", &["t11", "w5", "dim"], 0.0, false);
    place_text(&fixed, &elapsed, 10.0, TIMELINE_Y, 34.0, 14.0);

    let progress = ProgressWidget::new(PROGRESS_W as i32, PROGRESS_HIT_H, PROGRESS_BAR_H);
    place(
        &fixed,
        &progress,
        48.0,
        TIMELINE_Y - f64::from(PROGRESS_HIT_H) / 2.0,
        None,
        None,
    );

    let remaining = make_label("", &["t11", "w5", "dim"], 1.0, false);
    place_text(&fixed, &remaining, 321.0, TIMELINE_Y, 33.0, 14.0);

    // Shuffle (cx=87, cy=153, icon 18, box 30×30).
    let shuffle_btn = {
        let media = media.clone();
        IconActionButton::new("media-playlist-shuffle-symbolic", 18, move || {
            let snap = media.snapshot();
            if snap.has_player && snap.can.shuffle {
                media.send_command(ControlAction::Shuffle { on: !snap.shuffle });
            }
        })
    };
    place_center(&fixed, shuffle_btn.widget(), 87.0, CONTROLS_Y, 30.0, 30.0);

    // Prev (cx=135, cy=153, icon 26, box 36×32).
    let prev_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-backward-symbolic", 26, move || {
            media.send_command(ControlAction::Prev);
        })
    };
    place_center(&fixed, prev_btn.widget(), 135.0, CONTROLS_Y, 36.0, 32.0);

    // Play/Pause (cx=208, cy=153, icon 26, box 36×32).
    let play_btn = {
        let media = media.clone();
        IconActionButton::new("media-playback-start-symbolic", 26, move || {
            media.send_command(ControlAction::PlayPause);
        })
    };
    place_center(&fixed, play_btn.widget(), 208.0, CONTROLS_Y, 36.0, 32.0);

    // Next (cx=281, cy=153, icon 26, box 36×32).
    let next_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-forward-symbolic", 26, move || {
            media.send_command(ControlAction::Next);
        })
    };
    place_center(&fixed, next_btn.widget(), 281.0, CONTROLS_Y, 36.0, 32.0);

    // Kéo hoặc bấm thanh tiến độ để tua khi `can.seek && length_ms.is_some()`.
    let seek_state = Rc::new(RefCell::new(SeekState {
        enabled: false,
        length_ms: None,
        dragging: false,
        drag_start_x: 0.0,
    }));
    attach_seek_drag(&progress, &elapsed, &remaining, &seek_state, media);

    // Cập nhật chỉ nhãn thời gian & thanh tiến độ (dùng khi mở đầu và tick 1 Hz).
    let update_timeline = {
        let seek_state = Rc::clone(&seek_state);
        let elapsed = elapsed.clone();
        let remaining = remaining.clone();
        let progress = progress.clone();
        move |snap: &PlayerSnapshot| {
            if seek_state.borrow().dragging {
                return;
            }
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

    // Cập nhật toàn bộ giao diện từ `PlayerSnapshot`.
    let render_all = {
        let art = art.clone();
        let title = title.clone();
        let artist = artist.clone();
        let shuffle_btn = shuffle_btn.clone();
        let prev_btn = prev_btn.clone();
        let play_btn = play_btn.clone();
        let next_btn = next_btn.clone();
        let progress = progress.clone();
        let seek_state = Rc::clone(&seek_state);
        let update_timeline = update_timeline.clone();
        move |snap: &PlayerSnapshot| {
            art.set_art_path(snap.art_path.as_deref());
            title.set_text(&snap.title);
            artist.set_text(&snap.artist);

            let can_seek = snap.has_player && snap.can.seek && snap.length_ms.is_some();
            {
                let mut st = seek_state.borrow_mut();
                st.enabled = can_seek;
                st.length_ms = snap.length_ms;
            }
            progress.set_cursor_from_name(can_seek.then_some("pointer"));

            if !snap.has_player {
                shuffle_btn.set_orange(false);
                shuffle_btn.set_enabled(false);
                prev_btn.set_enabled(false);
                play_btn.set_icon_name("media-playback-start-symbolic");
                play_btn.set_enabled(false);
                next_btn.set_enabled(false);
            } else {
                let shuffle_supported = snap.can.shuffle;
                shuffle_btn.set_enabled(shuffle_supported);
                if shuffle_supported {
                    shuffle_btn.set_orange(snap.shuffle);
                } else {
                    shuffle_btn.set_orange(false);
                    shuffle_btn.set_enabled(false);
                }
                prev_btn.set_enabled(snap.can.prev);
                play_btn.set_icon_name(if snap.status == PlaybackStatus::Playing {
                    "media-playback-pause-symbolic"
                } else {
                    "media-playback-start-symbolic"
                });
                play_btn.set_enabled(can_toggle_playback(snap));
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
            let should_run = lc.music_active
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

fn attach_seek_drag(
    progress: &ProgressWidget,
    elapsed: &gtk::Label,
    remaining: &gtk::Label,
    seek_state: &Rc<RefCell<SeekState>>,
    media: &Media,
) {
    let drag = gtk::GestureDrag::new();
    drag.set_button(gdk::BUTTON_PRIMARY);

    let update_preview = {
        let progress = progress.clone();
        let elapsed = elapsed.clone();
        let remaining = remaining.clone();
        move |x: f64, len_ms: u64| -> u64 {
            let ratio = (x / PROGRESS_W).clamp(0.0, 1.0);
            let target_ms = (ratio * (len_ms as f64)).round() as u64;
            let (el_s, rem_s, r) = format_timeline(target_ms, Some(len_ms));
            elapsed.set_text(&el_s);
            remaining.set_text(&rem_s);
            progress.set_ratio(r);
            target_ms
        }
    };

    let st_begin = Rc::clone(seek_state);
    let preview_begin = update_preview.clone();
    drag.connect_drag_begin(move |gesture, start_x, _| {
        let mut st = st_begin.borrow_mut();
        if !st.enabled || st.length_ms.is_none() {
            gesture.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        st.dragging = true;
        st.drag_start_x = start_x;
        if let Some(len) = st.length_ms {
            preview_begin(start_x, len);
        }
    });

    let st_upd = Rc::clone(seek_state);
    let preview_upd = update_preview.clone();
    drag.connect_drag_update(move |_, offset_x, _| {
        let st = st_upd.borrow();
        if !st.dragging {
            return;
        }
        if let Some(len) = st.length_ms {
            preview_upd(st.drag_start_x + offset_x, len);
        }
    });

    let st_end = Rc::clone(seek_state);
    let media_end = media.clone();
    let preview_end = update_preview;
    drag.connect_drag_end(move |_, offset_x, _| {
        let target_ms = {
            let mut st = st_end.borrow_mut();
            if !st.dragging {
                return;
            }
            st.dragging = false;
            let x = st.drag_start_x + offset_x;
            st.length_ms.map(|len| preview_end(x, len))
        };
        if let Some(ms) = target_ms {
            media_end.send_command(ControlAction::Seek { ms });
        }
    });

    let st_cancel = Rc::clone(seek_state);
    let media_cancel = media.clone();
    let progress_cancel = progress.clone();
    let elapsed_cancel = elapsed.clone();
    let remaining_cancel = remaining.clone();
    let did_cancel = Rc::new(Cell::new(false));
    let flag_cancel = Rc::clone(&did_cancel);
    drag.connect_cancel(move |_, _| {
        let mut st = st_cancel.borrow_mut();
        if st.dragging {
            st.dragging = false;
            flag_cancel.set(true);
            let snap = media_cancel.snapshot();
            let pos = snap.position_at(now_ms());
            let (el_s, rem_s, r) = format_timeline(pos, snap.length_ms);
            elapsed_cancel.set_text(&el_s);
            remaining_cancel.set_text(&rem_s);
            progress_cancel.set_ratio(r);
        }
    });

    progress.add_controller(drag);
}
