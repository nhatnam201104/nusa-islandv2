//! Màn chọn thiết bị đầu ra âm thanh `View::MusicOutput` (`456 × 464` @ 1,25×, Mốc 3b).
//!
//! Bố cục:
//! - Hàng đầu: nút `"← Nhạc"` góc trái trên, viên chuyển 2 chế độ `"Đầu ra"` | `"Ứng dụng"` góc phải trên.
//! - Thanh Loa chính (`MixerRow` rộng `pt_px(341.0)`).
//! - Vạch chia ngang `.divider` `1 px`.
//! - `GtkScrolledWindow` danh sách thiết bị đầu ra hoặc danh sách ứng dụng phát âm.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;

use super::mixer::{MIXER_ROW_H, MixerRow, sync_app_rows};
use super::{CSS_ROOT, install_css, make_box, make_label, place, place_text};
use crate::feature::system::{AudioOutput, AudioState, SystemHandle, SystemOut};
use crate::metrics::{View, pt, pt_i32, pt_px};

const MARGIN_X: f64 = pt(12.0);
const CONTENT_W: f64 = pt_px(341.0);
const TOP_Y: f64 = pt(26.0);
const TOP_H: f64 = pt(24.0);
const BACK_W: f64 = pt(74.0);
const SWITCH_X: f64 = pt(225.0);
const SWITCH_W: f64 = pt(128.0);
const MASTER_Y: f64 = pt(62.0);
const DIVIDER_Y: f64 = pt(100.0);
const SCROLL_Y: f64 = pt(110.0);
const SCROLL_H: f64 = pt_px(248.0);

const LIST_SPACING: i32 = pt_i32(6.0);
const OUTPUT_ROW_H: f64 = pt_px(38.0);
const TILE_SIZE: f64 = pt_px(29.0);
const OUTPUT_ICON_PX: i32 = pt_i32(16.0);
const CHECK_ICON_PX: i32 = pt_i32(13.0);
const TEXT_X: f64 = TILE_SIZE + pt(10.0);
const TEXT_W: f64 = CONTENT_W - TEXT_X - pt(26.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputTab {
    Outputs,
    Apps,
}

pub(super) fn build(handle: SystemHandle) -> gtk::Widget {
    let size = View::MusicOutput.size();
    let fixed = gtk::Fixed::new();
    fixed.add_css_class(CSS_ROOT);
    fixed.set_size_request(size.width as i32, size.height as i32);
    install_css(&fixed);

    // 1. Nút viên "← Nhạc" góc trái trên.
    let back_pill = make_box(&["chip-dark"]);
    back_pill.set_cursor_from_name(Some("pointer"));
    let back_lbl = make_label("← Nhạc", &["t12", "w6"], 0.5, false);
    back_lbl.set_halign(gtk::Align::Center);
    back_lbl.set_valign(gtk::Align::Center);
    back_lbl.set_hexpand(true);
    back_lbl.set_vexpand(true);
    back_pill.append(&back_lbl);
    let back_click = gtk::GestureClick::new();
    let h_back = handle.clone();
    back_click.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        h_back.select_music_view();
    });
    back_pill.add_controller(back_click);
    place(&fixed, &back_pill, MARGIN_X, TOP_Y, Some(BACK_W), Some(TOP_H));

    // 2. Viên chuyển 2 chế độ "Đầu ra" | "Ứng dụng" góc phải trên.
    let (switch_fixed, out_tab_box, out_tab_lbl, apps_tab_box, apps_tab_lbl) = build_mode_switch();
    place(
        &fixed,
        &switch_fixed,
        SWITCH_X,
        TOP_Y,
        Some(SWITCH_W),
        Some(TOP_H),
    );

    // 3. Thanh âm lượng Loa chính.
    let master_row = MixerRow::new_with_width(true, CONTENT_W, &handle);
    place(
        &fixed,
        &master_row.root,
        MARGIN_X,
        MASTER_Y,
        Some(CONTENT_W),
        Some(MIXER_ROW_H),
    );

    // 4. Vạch chia ngang 1 px.
    place(
        &fixed,
        &make_box(&["divider"]),
        MARGIN_X,
        DIVIDER_Y,
        Some(CONTENT_W),
        Some(1.0),
    );

    // 5. Vùng cuộn chứa danh sách Đầu ra và danh sách Ứng dụng.
    let outputs_box = gtk::Box::new(gtk::Orientation::Vertical, LIST_SPACING);
    let apps_box = gtk::Box::new(gtk::Orientation::Vertical, LIST_SPACING);
    apps_box.set_visible(false);

    let scroll_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    scroll_content.append(&outputs_box);
    scroll_content.append(&apps_box);

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .kinetic_scrolling(false)
        .child(&scroll_content)
        .build();
    place(
        &fixed,
        &scrolled,
        MARGIN_X,
        SCROLL_Y,
        Some(CONTENT_W),
        Some(SCROLL_H),
    );

    let active_tab = Rc::new(Cell::new(OutputTab::Outputs));
    let app_rows: Rc<RefCell<Vec<MixerRow>>> = Rc::new(RefCell::new(Vec::new()));
    let rendered_outputs: Rc<RefCell<Option<Vec<AudioOutput>>>> = Rc::new(RefCell::new(None));

    let set_tab = {
        let active_tab = Rc::clone(&active_tab);
        let out_tab_box = out_tab_box.clone();
        let out_tab_lbl = out_tab_lbl.clone();
        let apps_tab_box = apps_tab_box.clone();
        let apps_tab_lbl = apps_tab_lbl.clone();
        let outputs_box = outputs_box.clone();
        let apps_box = apps_box.clone();
        let scrolled = scrolled.clone();
        Rc::new(move |tab: OutputTab| {
            if active_tab.get() == tab {
                return;
            }
            active_tab.set(tab);
            apply_tab_styles(
                tab,
                &out_tab_box,
                &out_tab_lbl,
                &apps_tab_box,
                &apps_tab_lbl,
            );
            outputs_box.set_visible(tab == OutputTab::Outputs);
            apps_box.set_visible(tab == OutputTab::Apps);
            scrolled.vadjustment().set_value(0.0);
        })
    };

    let click_out = gtk::GestureClick::new();
    let set_tab_out = Rc::clone(&set_tab);
    click_out.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        set_tab_out(OutputTab::Outputs);
    });
    out_tab_box.add_controller(click_out);

    let click_apps = gtk::GestureClick::new();
    let set_tab_apps = Rc::clone(&set_tab);
    click_apps.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        set_tab_apps(OutputTab::Apps);
    });
    apps_tab_box.add_controller(click_apps);

    apply_tab_styles(
        OutputTab::Outputs,
        &out_tab_box,
        &out_tab_lbl,
        &apps_tab_box,
        &apps_tab_lbl,
    );

    apply_audio_to_output_view(
        &handle.current_audio(),
        &master_row,
        &outputs_box,
        &rendered_outputs,
        &apps_box,
        &app_rows,
        &handle,
    );

    let fixed_w = fixed.downgrade();
    let master_row_c = master_row.clone();
    let outputs_box_c = outputs_box.clone();
    let rendered_outputs_c = Rc::clone(&rendered_outputs);
    let apps_box_c = apps_box.clone();
    let app_rows_c = Rc::clone(&app_rows);
    let handle_c = handle.clone();
    handle.subscribe_mixer(Rc::new(move |audio| {
        if fixed_w.upgrade().is_none() {
            return;
        }
        apply_audio_to_output_view(
            audio,
            &master_row_c,
            &outputs_box_c,
            &rendered_outputs_c,
            &apps_box_c,
            &app_rows_c,
            &handle_c,
        );
    }));

    fixed.upcast()
}

fn build_mode_switch() -> (gtk::Fixed, gtk::Box, gtk::Label, gtk::Box, gtk::Label) {
    let f = gtk::Fixed::new();
    f.set_size_request(SWITCH_W.round() as i32, TOP_H.round() as i32);

    let bg = make_box(&["chip-dark"]);
    bg.set_can_target(false);
    place(&f, &bg, 0.0, 0.0, Some(SWITCH_W), Some(TOP_H));

    let make_tab = |title: &str| {
        let b = make_box(&[]);
        b.set_cursor_from_name(Some("pointer"));
        let lbl = make_label(title, &["t12", "w6"], 0.5, false);
        lbl.set_halign(gtk::Align::Center);
        lbl.set_valign(gtk::Align::Center);
        lbl.set_hexpand(true);
        lbl.set_vexpand(true);
        b.append(&lbl);
        (b, lbl)
    };

    let (out_box, out_lbl) = make_tab("Đầu ra");
    let (apps_box, apps_lbl) = make_tab("Ứng dụng");
    place(&f, &out_box, pt(2.0), pt(2.0), Some(pt(59.0)), Some(pt(20.0)));
    place(&f, &apps_box, pt(62.0), pt(2.0), Some(pt(64.0)), Some(pt(20.0)));

    (f, out_box, out_lbl, apps_box, apps_lbl)
}

fn apply_tab_styles(
    active: OutputTab,
    out_box: &gtk::Box,
    out_lbl: &gtk::Label,
    apps_box: &gtk::Box,
    apps_lbl: &gtk::Label,
) {
    let style_one = |b: &gtk::Box, lbl: &gtk::Label, selected: bool| {
        if selected {
            b.add_css_class("chip-strong");
            lbl.remove_css_class("dim");
            lbl.remove_css_class("w6");
            lbl.add_css_class("w7");
        } else {
            b.remove_css_class("chip-strong");
            lbl.add_css_class("dim");
            lbl.remove_css_class("w7");
            lbl.add_css_class("w6");
        }
    };
    style_one(out_box, out_lbl, active == OutputTab::Outputs);
    style_one(apps_box, apps_lbl, active == OutputTab::Apps);
}

fn apply_audio_to_output_view(
    audio: &AudioState,
    master_row: &MixerRow,
    outputs_box: &gtk::Box,
    rendered_outputs: &Rc<RefCell<Option<Vec<AudioOutput>>>>,
    apps_box: &gtk::Box,
    app_rows: &Rc<RefCell<Vec<MixerRow>>>,
    handle: &SystemHandle,
) {
    master_row.update_node(audio.master.as_ref());
    sync_output_rows(&audio.outputs, outputs_box, rendered_outputs, handle);
    sync_app_rows(
        &audio.apps,
        CONTENT_W,
        apps_box,
        app_rows,
        handle,
        Some("Chưa có ứng dụng phát âm"),
    );
}

fn sync_output_rows(
    outputs: &[AudioOutput],
    outputs_box: &gtk::Box,
    rendered_outputs: &Rc<RefCell<Option<Vec<AudioOutput>>>>,
    handle: &SystemHandle,
) {
    if rendered_outputs
        .borrow()
        .as_deref()
        .is_some_and(|prev| prev == outputs)
    {
        return;
    }

    while let Some(child) = outputs_box.first_child() {
        outputs_box.remove(&child);
    }

    if outputs.is_empty() {
        let empty = make_label("Chưa có thiết bị đầu ra", &["t12", "w5", "dim"], 0.5, false);
        empty.set_margin_top(pt_i32(20.0));
        outputs_box.append(&empty);
    } else {
        for out in outputs {
            outputs_box.append(&build_output_row(out, handle));
        }
    }

    *rendered_outputs.borrow_mut() = Some(outputs.to_vec());
}

fn build_output_row(out: &AudioOutput, handle: &SystemHandle) -> gtk::Fixed {
    let row = gtk::Fixed::new();
    row.set_size_request(CONTENT_W.round() as i32, OUTPUT_ROW_H.round() as i32);
    row.set_hexpand(false);
    row.set_vexpand(false);
    row.set_cursor_from_name(Some("pointer"));

    let tile_cls = if out.active { "square-blue" } else { "square-grey" };
    let tile = make_box(&[tile_cls]);
    tile.set_can_target(false);
    let icon_name = normalize_output_icon(out.icon.as_deref());
    let icon = gtk::Image::from_icon_name(&icon_name);
    icon.set_pixel_size(OUTPUT_ICON_PX);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    icon.set_hexpand(true);
    icon.set_vexpand(true);
    if !out.active {
        icon.add_css_class("dim");
    }
    tile.append(&icon);
    place(
        &row,
        &tile,
        0.0,
        (OUTPUT_ROW_H - TILE_SIZE) / 2.0,
        Some(TILE_SIZE),
        Some(TILE_SIZE),
    );

    let name_classes: &[&str] = if out.active {
        &["t13", "w6"]
    } else {
        &["t13", "w6", "dim"]
    };
    let name_lbl = make_label(&out.name, name_classes, 0.0, true);
    name_lbl.set_can_target(false);

    if let Some(sub) = format_output_sublabel(out) {
        place_text(&row, &name_lbl, TEXT_X, pt(13.0), TEXT_W, pt(18.0));
        let sub_lbl = make_label(&sub, &["t11", "w5", "dim"], 0.0, true);
        sub_lbl.set_can_target(false);
        place_text(&row, &sub_lbl, TEXT_X, pt(27.0), TEXT_W, pt(15.0));
    } else {
        place_text(
            &row,
            &name_lbl,
            TEXT_X,
            OUTPUT_ROW_H / 2.0,
            TEXT_W,
            pt(18.0),
        );
    }

    if out.active {
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.set_pixel_size(CHECK_ICON_PX);
        check.set_can_target(false);
        let check_box = pt(16.0);
        place(
            &row,
            &check,
            CONTENT_W - pt(20.0),
            (OUTPUT_ROW_H - check_box) / 2.0,
            Some(check_box),
            Some(check_box),
        );
    }

    let click = gtk::GestureClick::new();
    let h = handle.clone();
    let out_id = out.id;
    click.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        h.send_audio_cmd(SystemOut::set_output(out_id));
    });
    row.add_controller(click);

    row
}

pub(super) fn normalize_output_icon(icon: Option<&str>) -> String {
    let trimmed = icon.map(str::trim).filter(|s| !s.is_empty());
    match trimmed {
        Some(name) if name.ends_with("-symbolic") => name.to_owned(),
        Some(name) => format!("{name}-symbolic"),
        None => "audio-speakers-symbolic".to_owned(),
    }
}

pub(super) fn format_output_sublabel(out: &AudioOutput) -> Option<String> {
    let origin = out
        .origin
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (origin, out.battery) {
        (Some(org), Some(pct)) => Some(format!("{org} · {pct}%")),
        (Some(org), None) => Some(org.to_owned()),
        (None, Some(pct)) => Some(format!("{pct}%")),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_output_icon_to_symbolic_with_fallback() {
        assert_eq!(normalize_output_icon(None), "audio-speakers-symbolic");
        assert_eq!(normalize_output_icon(Some("  ")), "audio-speakers-symbolic");
        assert_eq!(
            normalize_output_icon(Some("audio-headphones-symbolic")),
            "audio-headphones-symbolic"
        );
        assert_eq!(
            normalize_output_icon(Some("audio-headset")),
            "audio-headset-symbolic"
        );
    }

    #[test]
    fn formats_output_sublabel_with_origin_and_battery() {
        let mk = |origin: Option<&str>, battery: Option<u8>| AudioOutput {
            id: 1,
            name: "Headphones".into(),
            origin: origin.map(str::to_owned),
            icon: None,
            active: true,
            battery,
        };
        assert_eq!(format_output_sublabel(&mk(None, None)), None);
        assert_eq!(format_output_sublabel(&mk(Some("  "), None)), None);
        assert_eq!(
            format_output_sublabel(&mk(Some("Built-in Audio"), None)),
            Some("Built-in Audio".into())
        );
        assert_eq!(format_output_sublabel(&mk(None, Some(85))), Some("85%".into()));
        assert_eq!(
            format_output_sublabel(&mk(Some("Sony WH-1000XM5"), Some(72))),
            Some("Sony WH-1000XM5 · 72%".into())
        );
    }
}
