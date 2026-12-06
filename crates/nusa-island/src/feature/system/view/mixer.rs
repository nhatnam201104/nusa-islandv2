//! Ô `HomeSlot::Mixer` trên màn Home (`213 × 183` @ 1,25×, Mốc 3 T7).
//!
//! Hàng 1 cố định là Loa chính; vùng dưới là `GtkScrolledWindow` chứa các stream ứng dụng,
//! cuộn dọc khi có > 2 ứng dụng.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::{CSS_ROOT, install_css, make_box, make_label, place, place_text};
use crate::feature::HomeSlot;
use crate::feature::system::{AudioNode, AudioState, SystemHandle, SystemOut};
use crate::layout;
use crate::metrics::{pt, pt_i32, pt_px};

const ROW_X: f64 = pt(10.0);
const ROW_W: f64 = pt_px(151.0);
const ROW_H: f64 = pt_px(25.0);
const MASTER_Y: f64 = pt(29.5);
const APPS_Y: f64 = pt(60.5);
const APPS_SPACING: i32 = pt_i32(6.0);
const APPS_H: f64 = 2.0 * ROW_H + APPS_SPACING as f64;

const MUTE_HIT_X: f64 = pt(6.0);
const MUTE_HIT_SIZE: f64 = pt(14.0);
const MUTE_HIT_Y: f64 = (ROW_H - MUTE_HIT_SIZE) / 2.0;
const ICON_SIZE: i32 = pt_i32(11.0);
const SLIDER_HIT_X: f64 = pt(24.0);
const NAME_X: f64 = pt(25.0);
const NAME_W: f64 = pt(82.0);
const PCT_X: f64 = pt(104.0);
const PCT_W: f64 = pt(40.0);
const TEXT_CY: f64 = ROW_H / 2.0;
const TEXT_H: f64 = pt(16.0);

const DRAG_THROTTLE_US: i64 = 40_000;

#[derive(Default)]
struct RowState {
    node_id: Option<u32>,
    is_master: bool,
    volume: f64,
    muted: bool,
    dragging: bool,
    drag_start_row_x: f64,
    last_sent_us: i64,
}

#[derive(Clone)]
struct MixerRow {
    root: gtk::Fixed,
    fill: gtk::Box,
    icon: gtk::Image,
    name_lbl: gtk::Label,
    pct_lbl: gtk::Label,
    mute_hit: gtk::Box,
    slider_hit: gtk::Box,
    state: Rc<RefCell<RowState>>,
}

impl MixerRow {
    fn new(is_master: bool, handle: &SystemHandle) -> Self {
        let root = gtk::Fixed::new();
        root.set_size_request(ROW_W as i32, ROW_H as i32);
        root.set_hexpand(false);
        root.set_vexpand(false);

        let bg = make_box(&["mixer"]);
        bg.set_can_target(false);
        place(&root, &bg, 0.0, 0.0, Some(ROW_W), Some(ROW_H));

        let fill = make_box(&["mixer-fill"]);
        fill.set_can_target(false);
        fill.set_visible(false);
        place(&root, &fill, 0.0, 0.0, Some(ROW_H), Some(ROW_H));

        let mute_hit = make_box(&[]);
        mute_hit.set_cursor_from_name(Some("pointer"));
        let icon = gtk::Image::from_icon_name("audio-volume-muted-symbolic");
        icon.set_pixel_size(ICON_SIZE);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        mute_hit.append(&icon);
        place(
            &root,
            &mute_hit,
            MUTE_HIT_X,
            MUTE_HIT_Y,
            Some(MUTE_HIT_SIZE),
            Some(MUTE_HIT_SIZE),
        );

        let name_lbl = make_label("", &["t12", "w6"], 0.0, true);
        name_lbl.set_can_target(false);
        place_text(&root, &name_lbl, NAME_X, TEXT_CY, NAME_W, TEXT_H);

        let pct_lbl = make_label("", &["t11", "w6", "dim"], 1.0, false);
        pct_lbl.set_can_target(false);
        place_text(&root, &pct_lbl, PCT_X, TEXT_CY, PCT_W, TEXT_H);

        let slider_hit = make_box(&[]);
        slider_hit.set_cursor_from_name(Some("pointer"));
        place(
            &root,
            &slider_hit,
            SLIDER_HIT_X,
            0.0,
            Some(ROW_W - SLIDER_HIT_X),
            Some(ROW_H),
        );

        let state = Rc::new(RefCell::new(RowState {
            is_master,
            ..RowState::default()
        }));

        let row = Self {
            root,
            fill,
            icon,
            name_lbl,
            pct_lbl,
            mute_hit,
            slider_hit,
            state,
        };
        row.wire_gestures(handle);
        row
    }

    fn wire_gestures(&self, handle: &SystemHandle) {
        // Bấm icon để tắt/bật tiếng.
        let click = gtk::GestureClick::new();
        let st_click = Rc::clone(&self.state);
        let h_click = handle.clone();
        click.connect_released(move |gesture, _, _, _| {
            let cmd = {
                let s = st_click.borrow();
                let Some(id) = s.node_id else {
                    return;
                };
                if s.is_master {
                    SystemOut::set_mute(!s.muted)
                } else {
                    SystemOut::set_stream_mute(id, !s.muted)
                }
            };
            gesture.set_state(gtk::EventSequenceState::Claimed);
            h_click.send_audio_cmd(cmd);
        });
        self.mute_hit.add_controller(click);

        // Kéo hoặc bấm trên phần thanh trượt (x >= 24) để đổi âm lượng.
        let drag = gtk::GestureDrag::new();
        let row_begin = self.clone();
        drag.connect_drag_begin(move |gesture, x, _| {
            let Some(vol) = ({
                let mut s = row_begin.state.borrow_mut();
                if s.node_id.is_none() {
                    None
                } else {
                    let row_x = x + SLIDER_HIT_X;
                    s.dragging = true;
                    s.drag_start_row_x = row_x;
                    s.last_sent_us = 0;
                    Some((row_x / ROW_W).clamp(0.0, 1.0))
                }
            }) else {
                return;
            };
            gesture.set_state(gtk::EventSequenceState::Claimed);
            row_begin.render_level(vol, false);
        });

        let row_upd = self.clone();
        let h_upd = handle.clone();
        drag.connect_drag_update(move |_, offset_x, _| {
            let now_us = glib::monotonic_time();
            let maybe_cmd = {
                let mut s = row_upd.state.borrow_mut();
                if !s.dragging {
                    return;
                }
                let Some(id) = s.node_id else {
                    return;
                };
                let vol = ((s.drag_start_row_x + offset_x) / ROW_W).clamp(0.0, 1.0);
                s.volume = vol;
                let cmd = if now_us.saturating_sub(s.last_sent_us) >= DRAG_THROTTLE_US {
                    s.last_sent_us = now_us;
                    Some(volume_cmd(s.is_master, id, vol))
                } else {
                    None
                };
                Some((vol, cmd))
            };
            if let Some((vol, cmd)) = maybe_cmd {
                row_upd.render_level(vol, false);
                if let Some(c) = cmd {
                    h_upd.send_audio_cmd(c);
                }
            }
        });

        let row_end = self.clone();
        let h_end = handle.clone();
        drag.connect_drag_end(move |_, offset_x, _| {
            let maybe_send = {
                let mut s = row_end.state.borrow_mut();
                if !s.dragging {
                    return;
                }
                s.dragging = false;
                let Some(id) = s.node_id else {
                    return;
                };
                let vol = ((s.drag_start_row_x + offset_x) / ROW_W).clamp(0.0, 1.0);
                s.volume = vol;
                Some((vol, s.muted, volume_cmd(s.is_master, id, vol)))
            };
            if let Some((vol, muted, cmd)) = maybe_send {
                row_end.render_level(vol, muted);
                h_end.send_audio_cmd(cmd);
            }
        });

        let st_cancel = Rc::clone(&self.state);
        drag.connect_cancel(move |_, _| {
            st_cancel.borrow_mut().dragging = false;
        });

        self.slider_hit.add_controller(drag);
    }

    fn update_node(&self, node: Option<&AudioNode>) {
        let is_dragging = {
            let mut s = self.state.borrow_mut();
            match node {
                Some(n) => {
                    s.node_id = Some(n.id);
                    if !s.dragging {
                        s.volume = n.volume;
                    }
                    s.muted = n.muted;
                }
                None => {
                    s.node_id = None;
                    s.volume = 0.0;
                    s.muted = true;
                    s.dragging = false;
                }
            }
            s.dragging
        };

        match node {
            Some(n) => {
                let icon_name = row_icon_name(n);
                self.icon.set_icon_name(Some(icon_name));
                if n.muted {
                    self.icon.add_css_class("dim");
                } else {
                    self.icon.remove_css_class("dim");
                }
                self.name_lbl.set_text(&n.name);
                self.name_lbl.remove_css_class("dim");
                self.mute_hit.set_cursor_from_name(Some("pointer"));
                self.slider_hit.set_cursor_from_name(Some("pointer"));
                if !is_dragging {
                    self.render_level(n.volume, n.muted);
                }
            }
            None => {
                self.icon.set_icon_name(Some("audio-volume-muted-symbolic"));
                self.icon.add_css_class("dim");
                self.name_lbl.set_text("Chưa có loa");
                self.name_lbl.add_css_class("dim");
                self.mute_hit.set_cursor_from_name(None);
                self.slider_hit.set_cursor_from_name(None);
                self.fill.set_visible(false);
                self.pct_lbl.set_text("");
            }
        }
    }

    fn render_level(&self, volume: f64, muted: bool) {
        let clamped = volume.clamp(0.0, 1.0);
        if muted || clamped <= 0.0 {
            self.fill.set_visible(false);
        } else {
            let fill_w = (ROW_W * clamped).clamp(ROW_H, ROW_W);
            self.fill.set_size_request(fill_w.round() as i32, ROW_H as i32);
            self.fill.set_visible(true);
        }
        let pct = (volume.clamp(0.0, 1.5) * 100.0).round() as u16;
        self.pct_lbl.set_text(&format!("{pct}%"));
    }
}

pub(super) fn build(handle: SystemHandle) -> gtk::Widget {
    let size = layout::home_slot_size(HomeSlot::Mixer);
    let fixed = gtk::Fixed::new();
    fixed.add_css_class(CSS_ROOT);
    fixed.set_size_request(size.width as i32, size.height as i32);
    install_css(&fixed);

    let master_row = MixerRow::new(true, &handle);
    place(&fixed, &master_row.root, ROW_X, MASTER_Y, Some(ROW_W), Some(ROW_H));

    let apps_box = gtk::Box::new(gtk::Orientation::Vertical, APPS_SPACING);
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .kinetic_scrolling(false)
        .child(&apps_box)
        .build();
    place(&fixed, &scrolled, ROW_X, APPS_Y, Some(ROW_W), Some(APPS_H));

    let app_rows: Rc<RefCell<Vec<MixerRow>>> = Rc::new(RefCell::new(Vec::new()));

    apply_audio(
        &handle.current_audio(),
        &master_row,
        &apps_box,
        &app_rows,
        &handle,
    );

    let apps_box_w = apps_box.downgrade();
    let app_rows_c = Rc::clone(&app_rows);
    let master_row_c = master_row.clone();
    let handle_c = handle.clone();
    handle.subscribe_mixer(Rc::new(move |audio| {
        let Some(ab) = apps_box_w.upgrade() else {
            return;
        };
        apply_audio(audio, &master_row_c, &ab, &app_rows_c, &handle_c);
    }));

    fixed.upcast()
}

fn apply_audio(
    audio: &AudioState,
    master_row: &MixerRow,
    apps_box: &gtk::Box,
    app_rows: &Rc<RefCell<Vec<MixerRow>>>,
    handle: &SystemHandle,
) {
    master_row.update_node(audio.master.as_ref());

    let same_ids = {
        let rows = app_rows.borrow();
        rows.len() == audio.apps.len()
            && rows
                .iter()
                .zip(&audio.apps)
                .all(|(r, a)| r.state.borrow().node_id == Some(a.id))
    };

    if same_ids {
        let rows = app_rows.borrow();
        for (row, app) in rows.iter().zip(&audio.apps) {
            row.update_node(Some(app));
        }
        return;
    }

    while let Some(child) = apps_box.first_child() {
        apps_box.remove(&child);
    }
    let mut next_rows = Vec::with_capacity(audio.apps.len());
    for app in &audio.apps {
        let row = MixerRow::new(false, handle);
        row.update_node(Some(app));
        apps_box.append(&row.root);
        next_rows.push(row);
    }
    *app_rows.borrow_mut() = next_rows;
}

fn row_icon_name(node: &AudioNode) -> &str {
    if node.muted {
        return "audio-volume-muted-symbolic";
    }
    if let Some(custom) = node.icon.as_deref().filter(|s| !s.is_empty()) {
        return custom;
    }
    if node.volume <= 0.0 {
        "audio-volume-muted-symbolic"
    } else if node.volume < 0.34 {
        "audio-volume-low-symbolic"
    } else if node.volume < 0.67 {
        "audio-volume-medium-symbolic"
    } else {
        "audio-volume-high-symbolic"
    }
}

fn volume_cmd(is_master: bool, id: u32, volume: f64) -> SystemOut {
    let rounded = (volume * 1000.0).round() / 1000.0;
    if is_master {
        SystemOut::set_volume(rounded)
    } else {
        SystemOut::set_stream_volume(id, rounded)
    }
}
