//! Màn nhạc đầy đủ `View::Music` (`456 × 241` @ 1,25×, Mốc 2, T8).
//!
//! Toạ độ quy đổi theo tỷ lệ `PT_SCALE = 1,25` từ `spikes/notch-window/extension/nook/views/music.py::_full_player`,
//! bỏ huy hiệu "HQ" và nút lời bài hát ngoài phạm vi; nút loa chuyển sang `View::MusicOutput` (Mốc 3b).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};

use super::super::gesture::ScrollAccumulator;
use super::super::mpris::PlaybackStatus;
use super::super::protocol::ControlAction;
use super::super::state::PlayerSnapshot;
use super::super::{Media, MediaLifecycle, now_ms};
use super::parts::{
    ArtWidget, IconActionButton, ProgressWidget, can_toggle_playback, format_timeline, make_label,
    place, place_center, place_text,
};
use super::{CSS_ROOT, attach_scroll_controller, ensure_css};
use crate::metrics::{View, pt, pt_f32, pt_i32, pt_px};

const ART_SIZE: i32 = pt_i32(54.0);
const ART_RADIUS_RATIO: f64 = 0.13;
const PROGRESS_W: f64 = pt_px(267.0);
const PROGRESS_BAR_H: f32 = pt_f32(6.0);
const PROGRESS_HIT_H: i32 = pt_i32(14.0);
const CONTROLS_Y: f64 = pt(153.0);
const TIMELINE_Y: f64 = pt(114.5);
const TICK_INTERVAL_MS: u64 = 1000;

struct SeekState {
    enabled: bool,
    length_ms: Option<u64>,
    dragging: bool,
    drag_start_x: f64,
}

/// Dữ liệu hiển thị thuần cho `View::Music`, tách khỏi GTK để unit test đầy đủ.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MusicViewModel {
    pub title: String,
    pub artist: String,
    pub art_path: Option<String>,
    pub play_icon: &'static str,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_shuffle: bool,
    pub shuffle_active: bool,
    pub can_seek: bool,
    pub show_timeline: bool,
    pub elapsed: String,
    pub remaining: String,
    pub ratio: f64,
}

impl MusicViewModel {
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
                can_shuffle: false,
                shuffle_active: false,
                can_seek: false,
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
            can_shuffle: snap.can.shuffle,
            shuffle_active: snap.can.shuffle && snap.shuffle,
            can_seek: snap.can.seek && snap.length_ms.is_some(),
            show_timeline,
            elapsed,
            remaining,
            ratio,
        }
    }
}

/// Tính `(elapsed, remaining, ratio, show_timeline)` tại thời điểm `now_ms`.
pub(super) fn timeline_display(snap: &PlayerSnapshot, now_ms: u64) -> (String, String, f64, bool) {
    if snap.has_player && snap.length_ms.is_some() {
        let pos = snap.position_at(now_ms);
        let (el_s, rem_s, ratio) = format_timeline(pos, snap.length_ms);
        (el_s, rem_s, ratio, true)
    } else {
        (String::new(), String::new(), 0.0, false)
    }
}

/// Quy đổi vị trí con trỏ `x` trên thanh tiến độ `width` sang mili-giây cần tua.
pub(super) fn seek_ms_from_x(x: f64, width: f64, length_ms: u64) -> u64 {
    if !x.is_finite() || !width.is_finite() || width <= 0.0 {
        return 0;
    }
    let ratio = (x / width).clamp(0.0, 1.0);
    (ratio * (length_ms as f64)).round() as u64
}

/// Timer 1 Hz của `View::Music` chỉ chạy khi màn đang hiện, layer hiện và đang `Playing`.
pub(super) fn should_run_music_timer(snap: &PlayerSnapshot, lifecycle: MediaLifecycle) -> bool {
    lifecycle.music_active
        && lifecycle.visible
        && snap.has_player
        && snap.status == PlaybackStatus::Playing
}

/// Dựng widget màn `View::Music` (`456 × 241`).
pub(in crate::feature::media) fn build(media: &Media) -> gtk::Widget {
    let size = View::Music.size();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(size.width as i32, size.height as i32);
    fixed.add_css_class(CSS_ROOT);
    ensure_css(&fixed);

    let art = ArtWidget::new(ART_SIZE, ART_RADIUS_RATIO);
    place(
        &fixed,
        &art,
        pt(10.0),
        pt(42.0),
        Some(f64::from(ART_SIZE)),
        Some(f64::from(ART_SIZE)),
    );

    let title = make_label("", &["t15", "w7"], 0.0, true);
    place_text(&fixed, &title, pt(75.0), pt(61.0), pt(270.0), pt(20.0));

    let artist = make_label("", &["t14", "w5", "dim"], 0.0, true);
    place_text(&fixed, &artist, pt(75.0), pt(81.0), pt(270.0), pt(20.0));

    let elapsed = make_label("", &["t11", "w5", "dim"], 0.0, false);
    place_text(&fixed, &elapsed, pt(10.0), TIMELINE_Y, pt(34.0), pt(14.0));

    let progress = ProgressWidget::new(PROGRESS_W as i32, PROGRESS_HIT_H, PROGRESS_BAR_H);
    place(
        &fixed,
        &progress,
        pt(48.0),
        TIMELINE_Y - f64::from(PROGRESS_HIT_H) / 2.0,
        None,
        None,
    );

    let remaining = make_label("", &["t11", "w5", "dim"], 1.0, false);
    place_text(&fixed, &remaining, pt(321.0), TIMELINE_Y, pt(33.0), pt(14.0));

    // Shuffle (cx=108.75, cy=191.25, icon 23, box 37.5×37.5).
    let shuffle_btn = {
        let media = media.clone();
        IconActionButton::new("media-playlist-shuffle-symbolic", pt_i32(18.0), move || {
            let snap = media.snapshot();
            if snap.has_player && snap.can.shuffle {
                media.send_command(ControlAction::Shuffle { on: !snap.shuffle });
            }
        })
    };
    place_center(
        &fixed,
        shuffle_btn.widget(),
        pt(87.0),
        CONTROLS_Y,
        pt(30.0),
        pt(30.0),
    );

    // Prev / PlayPause / Next: icon 33, box 45×40.
    let main_icon_px = pt_i32(26.0);
    let prev_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-backward-symbolic", main_icon_px, move || {
            media.send_command(ControlAction::Prev);
        })
    };
    place_center(
        &fixed,
        prev_btn.widget(),
        pt(135.0),
        CONTROLS_Y,
        pt(36.0),
        pt(32.0),
    );

    // Play/Pause.
    let play_btn = {
        let media = media.clone();
        IconActionButton::new("media-playback-start-symbolic", main_icon_px, move || {
            media.send_command(ControlAction::PlayPause);
        })
    };
    place_center(
        &fixed,
        play_btn.widget(),
        pt(208.0),
        CONTROLS_Y,
        pt(36.0),
        pt(32.0),
    );

    // Next.
    let next_btn = {
        let media = media.clone();
        IconActionButton::new("media-seek-forward-symbolic", main_icon_px, move || {
            media.send_command(ControlAction::Next);
        })
    };
    place_center(
        &fixed,
        next_btn.widget(),
        pt(281.0),
        CONTROLS_Y,
        pt(36.0),
        pt(32.0),
    );

    // Nút Loa (cx=333, cy=153) chuyển sang màn chọn đầu ra `View::MusicOutput` (Mốc 3b).
    let output_btn = {
        let media = media.clone();
        IconActionButton::new("audio-speakers-symbolic", pt_i32(18.0), move || {
            media.select_music_output_view();
        })
    };
    output_btn.set_enabled(true);
    place_center(
        &fixed,
        output_btn.widget(),
        pt(333.0),
        CONTROLS_Y,
        pt(34.0),
        pt(34.0),
    );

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
            let (el_s, rem_s, ratio, visible) = timeline_display(snap, now_ms());
            elapsed.set_text(&el_s);
            remaining.set_text(&rem_s);
            progress.set_ratio(ratio);
            progress.set_visible(visible);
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
            let vm = MusicViewModel::from_snapshot(snap, now_ms());
            art.set_art_path(vm.art_path.as_deref());
            title.set_text(&vm.title);
            artist.set_text(&vm.artist);

            {
                let mut st = seek_state.borrow_mut();
                st.enabled = vm.can_seek;
                st.length_ms = snap.length_ms;
            }
            progress.set_cursor_from_name(vm.can_seek.then_some("pointer"));

            shuffle_btn.set_orange(vm.shuffle_active);
            shuffle_btn.set_enabled(vm.can_shuffle);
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
            let should_run = should_run_music_timer(&snap, lc);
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
            let target_ms = seek_ms_from_x(x, PROGRESS_W, len_ms);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::media::mpris::CanControls;

    fn sample_snap(status: PlaybackStatus) -> PlayerSnapshot {
        PlayerSnapshot {
            has_player: true,
            player_name: Some("nusatest".into()),
            status,
            title: "Bài Hát".into(),
            artist: "Nghệ Sĩ".into(),
            album: "Album".into(),
            art_path: Some("/tmp/art.png".into()),
            length_ms: Some(200_000),
            position_ms: 50_000,
            at_ms: 1000,
            rate: 1.0,
            can: CanControls {
                play: true,
                pause: true,
                next: true,
                prev: false,
                seek: true,
                shuffle: true,
            },
            shuffle: true,
        }
    }

    #[test]
    fn view_model_maps_empty_playing_paused_and_unknown_length() {
        let empty = MusicViewModel::from_snapshot(&PlayerSnapshot::default(), 5000);
        assert_eq!(empty.title, "Không có gì đang phát");
        assert_eq!(empty.artist, "");
        assert_eq!(empty.art_path, None);
        assert_eq!(empty.play_icon, "media-playback-start-symbolic");
        assert!(!empty.can_play_pause);
        assert!(!empty.can_prev);
        assert!(!empty.can_next);
        assert!(!empty.can_shuffle);
        assert!(!empty.shuffle_active);
        assert!(!empty.can_seek);
        assert!(!empty.show_timeline);

        // Đang Playing ở 1000 + 10000 ms = 60_000 ms (30%).
        let playing = sample_snap(PlaybackStatus::Playing);
        let vm_play = MusicViewModel::from_snapshot(&playing, 11_000);
        assert_eq!(vm_play.play_icon, "media-playback-pause-symbolic");
        assert!(vm_play.can_play_pause);
        assert!(!vm_play.can_prev);
        assert!(vm_play.can_next);
        assert!(vm_play.can_shuffle);
        assert!(vm_play.shuffle_active);
        assert!(vm_play.can_seek);
        assert!(vm_play.show_timeline);
        assert_eq!(vm_play.elapsed, "1:00");
        assert_eq!(vm_play.remaining, "-2:20");
        assert!((vm_play.ratio - 0.3).abs() < 1e-6);

        // Không có length_ms → ẩn timeline và tắt seek; shuffle tắt quyền → shuffle_active false.
        let mut unknown = sample_snap(PlaybackStatus::Paused);
        unknown.length_ms = None;
        unknown.can.shuffle = false;
        let vm_unk = MusicViewModel::from_snapshot(&unknown, 11_000);
        assert_eq!(vm_unk.play_icon, "media-playback-start-symbolic");
        assert!(!vm_unk.can_seek);
        assert!(!vm_unk.show_timeline);
        assert!(!vm_unk.shuffle_active);
        assert_eq!(vm_unk.elapsed, "");
    }

    #[test]
    fn seek_ms_from_x_clamps_and_handles_invalid_inputs() {
        assert_eq!(seek_ms_from_x(133.5, 267.0, 200_000), 100_000);
        assert_eq!(seek_ms_from_x(-10.0, 267.0, 200_000), 0);
        assert_eq!(seek_ms_from_x(500.0, 267.0, 200_000), 200_000);
        assert_eq!(seek_ms_from_x(f64::NAN, 267.0, 200_000), 0);
        assert_eq!(seek_ms_from_x(10.0, 0.0, 200_000), 0);
    }

    #[test]
    fn music_timer_runs_only_when_visible_active_and_playing() {
        let playing = sample_snap(PlaybackStatus::Playing);
        let paused = sample_snap(PlaybackStatus::Paused);
        let empty = PlayerSnapshot::default();
        let lc_on = MediaLifecycle {
            visible: true,
            music_active: true,
            ..MediaLifecycle::default()
        };
        assert!(should_run_music_timer(&playing, lc_on));
        assert!(!should_run_music_timer(&paused, lc_on));
        assert!(!should_run_music_timer(&empty, lc_on));
        assert!(!should_run_music_timer(
            &playing,
            MediaLifecycle {
                visible: false,
                ..lc_on
            }
        ));
        assert!(!should_run_music_timer(
            &playing,
            MediaLifecycle {
                music_active: false,
                ..lc_on
            }
        ));
    }
}
