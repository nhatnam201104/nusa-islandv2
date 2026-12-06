use super::*;
use crate::metrics::{COLLAPSED, EXPANDED_RADIUS, OSD_COLLAPSED_WIDTH, SURFACE_WIDTH};
use crate::protocol::DockSize;

#[test]
fn view_layer_sits_centered_at_the_top_with_the_view_size() {
    let music = View::Music.size();
    let r = layer_rect(Layer::View(View::Music), &Outline::hidden());
    assert_eq!(
        r,
        Rect {
            x: (SURFACE_WIDTH - music.width) / 2.0,
            y: 0.0,
            w: music.width,
            h: music.height
        }
    );
}

#[test]
fn collapsed_layer_follows_the_target_body() {
    let r = layer_rect(Layer::Collapsed(FeatureId::Media), &Outline::collapsed());
    assert_eq!(
        r,
        Rect {
            x: (SURFACE_WIDTH - COLLAPSED.width) / 2.0,
            y: 0.0,
            w: COLLAPSED.width,
            h: COLLAPSED.height
        }
    );
    let docked = Outline::docked(DockSize { w: 300, h: 32 });
    let r = layer_rect(Layer::Collapsed(FeatureId::Media), &docked);
    assert_eq!(
        (r.x, r.w, r.h),
        ((SURFACE_WIDTH - 300.0) / 2.0, 300.0, 32.0)
    );
}

#[test]
fn collapsed_regions_are_squares_at_both_ends() {
    let (left, right) = collapsed_regions(COLLAPSED.width, COLLAPSED.height);
    assert_eq!(
        left,
        Rect {
            x: 0.0,
            y: 0.0,
            w: COLLAPSED.height,
            h: COLLAPSED.height
        }
    );
    assert_eq!(
        right,
        Rect {
            x: COLLAPSED.width - COLLAPSED.height,
            y: 0.0,
            w: COLLAPSED.height,
            h: COLLAPSED.height
        }
    );
}

#[test]
fn collapsed_regions_never_overlap_on_a_narrow_body() {
    let (left, right) = collapsed_regions(50.0, COLLAPSED.height);
    assert_eq!(left.w, 25.0);
    assert_eq!(right.x, 25.0);
    assert_eq!(right.w, 25.0);
}

#[test]
fn rest_clip_matches_the_body_corners() {
    let c = rest_clip(&Outline::expanded(View::Home));
    assert_eq!(c.rect.w, View::Home.size().width);
    assert_eq!(
        (c.top, c.bottom),
        (0.0, EXPANDED_RADIUS),
        "notch: square top, ears are outside the body"
    );
    let d = rest_clip(&Outline::docked(DockSize { w: 300, h: 32 }));
    assert_eq!(
        (d.top, d.bottom),
        (16.0, 16.0),
        "capsule: round on all four corners"
    );
}

#[test]
fn member_changes_report_leavers_before_newcomers() {
    let home = Layer::View(View::Home);
    let tray = Layer::View(View::Tray);
    let media = Layer::Collapsed(FeatureId::Media);
    assert_eq!(member_changes(&[home], &[tray, home]), [(tray, true)]);
    assert_eq!(
        member_changes(&[tray, home], &[media]),
        [(tray, false), (home, false), (media, true)]
    );
    assert!(member_changes(&[home], &[home]).is_empty());
}

#[test]
fn home_slots_tile_between_the_four_dividers() {
    let home = View::Home.size();
    let rects: Vec<Rect> = HomeSlot::ALL.into_iter().map(home_slot_rect).collect();
    assert_eq!(rects[0].x, 0.0);
    for (i, &dx) in HOME_DIVIDERS_X.iter().enumerate() {
        assert_eq!(rects[i].x + rects[i].w, dx);
        assert_eq!(rects[i + 1].x, dx + 1.0);
    }
    let last = rects.last().unwrap();
    assert_eq!(last.x + last.w, home.width);
    for r in &rects {
        assert_eq!((r.y, r.h), (0.0, home.height));
        assert!(r.w > 0.0);
    }
    for slot in HomeSlot::ALL {
        assert_eq!(HomeSlot::from_name(slot.as_str()), Some(slot));
    }
    assert_eq!(HomeSlot::from_name("nope"), None);
}

#[test]
fn clamp_collapsed_width_handles_bounds_and_non_finite() {
    assert_eq!(clamp_collapsed_width(OSD_COLLAPSED_WIDTH), Some(OSD_COLLAPSED_WIDTH));
    assert_eq!(clamp_collapsed_width(120.0), Some(COLLAPSED.width));
    assert_eq!(clamp_collapsed_width(900.0), Some(MAX_COLLAPSED_WIDTH));
    assert_eq!(clamp_collapsed_width(f64::NAN), None);
    assert_eq!(clamp_collapsed_width(f64::INFINITY), None);
}

#[test]
fn collapsed_outline_widens_edge_and_keeps_docked_capsule_width() {
    assert_eq!(collapsed_outline(None, None), Outline::collapsed());
    assert_eq!(
        collapsed_outline(None, Some(OSD_COLLAPSED_WIDTH)),
        Outline::collapsed_wide(OSD_COLLAPSED_WIDTH)
    );
    let small_dock = DockSize { w: 275, h: 32 };
    assert_eq!(
        collapsed_outline(Some(small_dock), None),
        Outline::docked(small_dock)
    );
    let docked_osd = collapsed_outline(Some(small_dock), Some(OSD_COLLAPSED_WIDTH));
    assert_eq!(docked_osd, Outline::docked(small_dock));
    assert_eq!((docked_osd.width, docked_osd.height), (275.0, 32.0));
    assert_eq!((docked_osd.ear, docked_osd.top_radius), (0.0, 16.0));
    let big_dock = DockSize { w: 440, h: 32 };
    assert_eq!(
        collapsed_outline(Some(big_dock), Some(OSD_COLLAPSED_WIDTH)).width,
        440.0
    );
}

#[test]
fn home_layout_shrinks_and_centers_from_empty_to_full() {
    let full = HomeLayout::full();
    assert_eq!(full.panel_size(), View::Home.size());
    assert_eq!(full.dividers_x(), HOME_DIVIDERS_X.to_vec());

    // 3 ô thật mặc định (Media 280 + Mixer 213 + Meters 213 + 2 vạch 1 = 708 × 183).
    let three = HomeLayout::full().with_available(&[
        HomeSlot::Media,
        HomeSlot::Mixer,
        HomeSlot::Meters,
    ]);
    assert_eq!(three.panel_size().width, 708.0);
    assert_eq!(three.panel_size().height, HOME_HEIGHT);
    assert_eq!(three.dividers_x(), vec![280.0, 494.0]);
    let rects = three.slot_rects();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0], (HomeSlot::Media, Rect { x: 0.0, y: 0.0, w: 280.0, h: HOME_HEIGHT }));
    assert_eq!(rects[1], (HomeSlot::Mixer, Rect { x: 281.0, y: 0.0, w: 213.0, h: HOME_HEIGHT }));
    assert_eq!(rects[2], (HomeSlot::Meters, Rect { x: 495.0, y: 0.0, w: 213.0, h: HOME_HEIGHT }));

    // 1 ô hẹp vẫn rộng tối thiểu HOME_MIN_WIDTH và căn giữa ô đó.
    let single = three.with_configured(&[HomeSlot::Mixer]);
    assert_eq!(single.panel_size().width, HOME_MIN_WIDTH);
    assert!(single.dividers_x().is_empty());
    let single_rects = single.slot_rects();
    assert_eq!(single_rects[0].1.x, ((HOME_MIN_WIDTH - 213.0) / 2.0).round());

    // 0 ô vẫn giữ khung tối thiểu HOME_MIN_WIDTH.
    let empty = single.with_configured(&[]);
    assert_eq!(empty.panel_size().width, HOME_MIN_WIDTH);
    assert!(empty.slot_rects().is_empty());
}

#[test]
fn home_layout_preserves_unowned_slots_when_reordering() {
    let layout = HomeLayout::full().with_available(&[
        HomeSlot::Media,
        HomeSlot::Mixer,
        HomeSlot::Meters,
    ]);
    // Kéo Meters (index 2) sang Mixer (index 1): Timer & Week vẫn giữ nguyên chỗ cũ.
    let moved_left = layout.move_slot(HomeSlot::Meters, 1);
    assert_eq!(
        moved_left.configured_slots(),
        vec![
            HomeSlot::Media,
            HomeSlot::Timer,
            HomeSlot::Meters,
            HomeSlot::Mixer,
            HomeSlot::Week,
        ]
    );
    assert_eq!(
        moved_left.active_slots(),
        vec![HomeSlot::Media, HomeSlot::Meters, HomeSlot::Mixer]
    );

    // Kéo Media (index 0) sang phải cuối (index 2).
    let moved_right = moved_left.move_slot(HomeSlot::Media, 2);
    assert_eq!(
        moved_right.configured_slots(),
        vec![
            HomeSlot::Meters,
            HomeSlot::Timer,
            HomeSlot::Mixer,
            HomeSlot::Media,
            HomeSlot::Week,
        ]
    );
}

#[test]
fn home_layout_remove_restore_drop_target_and_drag_out() {
    let base = HomeLayout::full().with_available(&[
        HomeSlot::Media,
        HomeSlot::Mixer,
        HomeSlot::Meters,
    ]);
    assert_eq!(base.drop_target_index(-10.0), 0);
    assert_eq!(base.drop_target_index(140.0), 0);
    assert_eq!(base.drop_target_index(321.0), 1);
    assert_eq!(base.drop_target_index(600.0), 2);
    assert_eq!(base.drop_target_index(999.0), 2);
    assert_eq!(base.drop_indicator_x(HomeSlot::Meters, 2), None);
    assert_eq!(base.drop_indicator_x(HomeSlot::Meters, 1), Some(280.0));
    assert_eq!(base.drop_indicator_x(HomeSlot::Media, 1), Some(494.0));

    assert!(!base.is_drag_out_remove(350.0, 90.0));
    assert!(base.is_drag_out_remove(350.0, HOME_HEIGHT + 1.0));
    assert!(base.is_drag_out_remove(350.0, -45.0));
    assert!(base.is_drag_out_remove(-80.0, 50.0));
    assert!(base.is_drag_out_remove(800.0, 50.0));

    let removed = base.remove_slot(HomeSlot::Mixer);
    assert_eq!(
        removed.active_slots(),
        vec![HomeSlot::Media, HomeSlot::Meters]
    );
    assert_eq!(removed.hidden_available_slots(), vec![HomeSlot::Mixer]);
    assert_eq!(removed.panel_size().width, 494.0);

    let restored = removed.restore_slot(HomeSlot::Mixer);
    assert_eq!(
        restored.active_slots(),
        vec![HomeSlot::Media, HomeSlot::Meters, HomeSlot::Mixer]
    );
    assert!(restored.hidden_available_slots().is_empty());

    // Lọc trùng khi nạp danh sách từ ngoài.
    let dedup = base.with_configured(&[HomeSlot::Mixer, HomeSlot::Mixer, HomeSlot::Media]);
    assert_eq!(dedup.configured_slots(), vec![HomeSlot::Mixer, HomeSlot::Media]);
}
