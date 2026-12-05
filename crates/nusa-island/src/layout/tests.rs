use super::*;
use crate::metrics::{COLLAPSED, SURFACE_WIDTH};
use crate::protocol::DockSize;

#[test]
fn view_layer_sits_centered_at_the_top_with_the_view_size() {
    let r = layer_rect(Layer::View(View::Music), &Outline::hidden());
    assert_eq!(
        r,
        Rect {
            x: (SURFACE_WIDTH - 365.0) / 2.0,
            y: 0.0,
            w: 365.0,
            h: 193.0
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
    let (left, right) = collapsed_regions(232.0, 34.0);
    assert_eq!(
        left,
        Rect {
            x: 0.0,
            y: 0.0,
            w: 34.0,
            h: 34.0
        }
    );
    assert_eq!(
        right,
        Rect {
            x: 198.0,
            y: 0.0,
            w: 34.0,
            h: 34.0
        }
    );
}

#[test]
fn collapsed_regions_never_overlap_on_a_narrow_body() {
    let (left, right) = collapsed_regions(50.0, 34.0);
    assert_eq!(left.w, 25.0);
    assert_eq!(right.x, 25.0);
    assert_eq!(right.w, 25.0);
}

#[test]
fn rest_clip_matches_the_body_corners() {
    let c = rest_clip(&Outline::expanded(View::Home));
    assert_eq!(c.rect.w, 1050.0);
    assert_eq!(
        (c.top, c.bottom),
        (0.0, 24.0),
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
    assert_eq!(clamp_collapsed_width(312.0), Some(312.0));
    assert_eq!(clamp_collapsed_width(120.0), Some(COLLAPSED.width));
    assert_eq!(clamp_collapsed_width(900.0), Some(MAX_COLLAPSED_WIDTH));
    assert_eq!(clamp_collapsed_width(f64::NAN), None);
    assert_eq!(clamp_collapsed_width(f64::INFINITY), None);
}

#[test]
fn collapsed_outline_widens_edge_and_docked_without_shrinking_dock() {
    assert_eq!(collapsed_outline(None, None), Outline::collapsed());
    assert_eq!(
        collapsed_outline(None, Some(312.0)),
        Outline::collapsed_wide(312.0)
    );
    let small_dock = DockSize { w: 220, h: 32 };
    assert_eq!(
        collapsed_outline(Some(small_dock), None),
        Outline::docked(small_dock)
    );
    let wide_dock = collapsed_outline(Some(small_dock), Some(312.0));
    assert_eq!((wide_dock.width, wide_dock.height), (312.0, 32.0));
    assert_eq!((wide_dock.ear, wide_dock.top_radius), (0.0, 16.0));
    let big_dock = DockSize { w: 360, h: 32 };
    assert_eq!(collapsed_outline(Some(big_dock), Some(312.0)).width, 360.0);
}
