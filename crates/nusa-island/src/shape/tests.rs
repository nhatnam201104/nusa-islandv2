use super::*;
use crate::metrics::{
    COLLAPSED, COLLAPSED_EAR, COLLAPSED_RADIUS, EXPANDED_EAR, EXPANDED_RADIUS, GLASS_BOTTOM_ALPHA,
    GLASS_RIM_ALPHA, SURFACE_HEIGHT, SURFACE_WIDTH, TABBAR_GAP, TABBAR_HEIGHT, View,
};
use crate::motion::{Lerp, Tween};
use crate::protocol::DockSize;

const EPS: f64 = 1e-9;

fn points(path: &[Segment]) -> Vec<Point> {
    path.iter()
        .flat_map(|s| match *s {
            Segment::MoveTo(p) | Segment::LineTo(p) => vec![p],
            Segment::ConicTo { ctrl, end, .. } => vec![ctrl, end],
            Segment::Close => vec![],
        })
        .collect()
}

fn assert_symmetric(path: &[Segment], center_x: f64) {
    let pts = points(path);
    for p in &pts {
        let mirrored = pts
            .iter()
            .any(|q| (q.x - (2.0 * center_x - p.x)).abs() < EPS && (q.y - p.y).abs() < EPS);
        assert!(mirrored, "no mirror for {p:?}");
    }
}

fn assert_inside(path: &[Segment], b: Rect) {
    for p in points(path) {
        assert!(
            p.x >= b.x - EPS && p.x <= b.x + b.w + EPS,
            "{p:?} outside {b:?}"
        );
        assert!(
            p.y >= b.y - EPS && p.y <= b.y + b.h + EPS,
            "{p:?} outside {b:?}"
        );
    }
}

#[test]
fn collapsed_outline_matches_metrics() {
    let o = Outline::collapsed();
    assert_eq!(o.center_x, SURFACE_WIDTH / 2.0);
    assert_eq!((o.width, o.height), (COLLAPSED.width, COLLAPSED.height));
    assert_eq!(
        (o.ear, o.radius, o.glass),
        (COLLAPSED_EAR, COLLAPSED_RADIUS, 0.0)
    );
    let b = o.bounds();
    assert_eq!(b.w, COLLAPSED.width + 2.0 * COLLAPSED_EAR);
    assert_eq!(b.x, SURFACE_WIDTH / 2.0 - b.w / 2.0);
}

#[test]
fn collapsed_wide_clamps_to_valid_range_and_keeps_collapsed_profile() {
    let o = Outline::collapsed_wide(crate::metrics::OSD_COLLAPSED_WIDTH);
    assert_eq!(o.width, crate::metrics::OSD_COLLAPSED_WIDTH);
    assert_eq!(
        (o.height, o.ear, o.top_radius, o.radius, o.glass),
        (COLLAPSED.height, COLLAPSED_EAR, 0.0, COLLAPSED_RADIUS, 0.0)
    );
    assert_eq!(Outline::collapsed_wide(100.0).width, COLLAPSED.width);
    assert_eq!(
        Outline::collapsed_wide(999.0).width,
        crate::metrics::MAX_COLLAPSED_WIDTH
    );
    assert_eq!(Outline::collapsed_wide(f64::NAN).width, COLLAPSED.width);
    assert_eq!(
        Outline::collapsed_wide(f64::INFINITY).width,
        COLLAPSED.width
    );
}

#[test]
fn expanded_outline_uses_view_size_and_full_glass() {
    let o = Outline::expanded(View::Home);
    let expected = View::Home.size();
    assert_eq!((o.width, o.height), (expected.width, expected.height));
    assert_eq!(
        (o.ear, o.radius, o.glass),
        (EXPANDED_EAR, EXPANDED_RADIUS, 1.0)
    );
}

#[test]
fn docked_outline_is_a_capsule_without_ears() {
    let o = Outline::docked(DockSize { w: 300, h: 32 });
    assert_eq!(
        (o.width, o.height, o.ear, o.radius, o.glass),
        (300.0, 32.0, 0.0, 16.0, 0.0)
    );
    assert_eq!(o.top_radius, 16.0);
    assert_eq!(o.bounds().w, 300.0, "no ears on a capsule");
}

#[test]
fn docked_path_rounds_top_corners_into_a_capsule() {
    let o = Outline::docked(DockSize { w: 300, h: 32 });
    let path = outline_path(&o);
    assert_eq!(
        path[0],
        Segment::MoveTo(Point {
            x: o.left() + 16.0,
            y: 0.0
        })
    );
    let Segment::ConicTo { ctrl, end, .. } = path[2] else {
        panic!("expected top-right corner")
    };
    assert_eq!(
        ctrl,
        Point {
            x: o.right(),
            y: 0.0
        }
    );
    assert_eq!(
        end,
        Point {
            x: o.right(),
            y: 16.0
        }
    );
    assert_symmetric(&path, o.center_x);
    assert_inside(&path, o.bounds());
}

#[test]
fn collapsed_to_capsule_morphs_without_jumps() {
    let a = Outline::collapsed();
    let b = Outline::docked(DockSize { w: 300, h: 32 });
    let start_x = |o: &Outline| match outline_path(o)[0] {
        Segment::MoveTo(p) => p.x - o.left(),
        _ => unreachable!(),
    };
    let samples: Vec<f64> = (0..=20)
        .map(|i| start_x(&Outline::lerp(a, b, f64::from(i) / 20.0)))
        .collect();
    // Góc trên đi liên tục từ tai lõm (−COLLAPSED_EAR) sang bo lồi (+16), không nhảy cóc.
    let step = (16.0 + COLLAPSED_EAR) / 20.0;
    assert!((samples[0] + COLLAPSED_EAR).abs() < EPS && (samples[20] - 16.0).abs() < EPS);
    assert!(
        samples
            .windows(2)
            .all(|w| w[1] >= w[0] && w[1] - w[0] <= step + EPS)
    );
}

#[test]
fn every_view_fits_the_surface_with_tab_bar() {
    for &view in View::ALL {
        let o = Outline::expanded(view);
        let b = o.bounds();
        assert!(b.w <= SURFACE_WIDTH, "{view:?} too wide: {}", b.w);
        assert!(
            o.height + TABBAR_GAP + TABBAR_HEIGHT <= SURFACE_HEIGHT,
            "{view:?} too tall"
        );
    }
}

#[test]
fn outline_path_is_closed_symmetric_and_bounded() {
    for o in [
        Outline::collapsed(),
        Outline::expanded(View::Music),
        Outline::expanded(View::Home),
    ] {
        let path = outline_path(&o);
        assert!(matches!(path.first(), Some(Segment::MoveTo(_))));
        assert_eq!(path.last(), Some(&Segment::Close));
        assert_symmetric(&path, o.center_x);
        assert_inside(&path, o.bounds());
    }
}

#[test]
fn ears_are_concave_toward_the_top_edge() {
    let o = Outline::expanded(View::Music);
    let path = outline_path(&o);
    // Đoạn ngay sau mép trên là tai phải: control nằm trên mép (y = 0), điểm cuối ở cạnh phải, sâu `ear`.
    let Segment::ConicTo { ctrl, end, weight } = path[2] else {
        panic!("expected ear conic")
    };
    assert_eq!(
        ctrl,
        Point {
            x: o.right(),
            y: 0.0
        }
    );
    assert_eq!(
        end,
        Point {
            x: o.right(),
            y: o.ear
        }
    );
    assert!((weight - QUARTER_CIRCLE_WEIGHT).abs() < EPS);
}

#[test]
fn clamping_fixes_degenerate_geometry() {
    let o = Outline {
        center_x: 0.0,
        width: 50.0,
        height: 0.2,
        ear: 30.0,
        top_radius: 0.0,
        radius: 100.0,
        glass: 0.0,
    }
    .clamped();
    assert_eq!(o.height, 1.0);
    assert_eq!(o.ear, 0.5);
    assert!(o.radius <= o.width / 2.0 && o.radius <= o.height - o.ear);
    let o = Outline {
        center_x: 0.0,
        width: -5.0,
        height: 40.0,
        ear: -2.0,
        top_radius: -3.0,
        radius: -1.0,
        glass: 0.0,
    }
    .clamped();
    assert_eq!(
        (o.width, o.ear, o.top_radius, o.radius),
        (1.0, 0.0, 0.0, 0.0)
    );
}

#[test]
fn path_of_degenerate_outline_stays_finite() {
    let o = Outline {
        center_x: 10.0,
        width: 0.0,
        height: 0.0,
        ear: 9.0,
        top_radius: 40.0,
        radius: 50.0,
        glass: 1.0,
    };
    for p in points(&outline_path(&o)) {
        assert!(p.x.is_finite() && p.y.is_finite());
    }
}

#[test]
fn glass_top_follows_rule() {
    // max(35% chiều cao, cao − GLASS_HEIGHT)
    assert!(
        (Outline::expanded(View::Home).glass_top()
            - (View::Home.size().height - crate::metrics::GLASS_HEIGHT))
            .abs()
            < EPS
    );
    assert!(
        (Outline::expanded(View::Tray).glass_top()
            - View::Tray.size().height * crate::metrics::GLASS_MIN_TOP_RATIO)
            .abs()
            < EPS
    );
}

#[test]
fn fill_is_solid_black_without_glass() {
    assert_eq!(fill(&Outline::collapsed()), Fill::Solid(Rgba::BLACK));
}

#[test]
fn fill_gradient_fades_to_bottom_alpha() {
    let Fill::Gradient(stops) = fill(&Outline::expanded(View::Home)) else {
        panic!("expected gradient")
    };
    assert_eq!(stops.len(), 4);
    assert_eq!(stops[0].color.a, 1.0);
    assert_eq!(stops[1].color.a, 1.0);
    assert!((stops[3].color.a - GLASS_BOTTOM_ALPHA).abs() < EPS);
    assert!(stops.windows(2).all(|w| w[1].offset >= w[0].offset));
    assert!(stops.iter().all(|s| (0.0..=1.0).contains(&s.offset)));
}

#[test]
fn half_glass_is_halfway_transparent() {
    let o = Outline {
        glass: 0.5,
        ..Outline::expanded(View::Home)
    };
    let Fill::Gradient(stops) = fill(&o) else {
        panic!("expected gradient")
    };
    assert!((stops[3].color.a - (1.0 - (1.0 - GLASS_BOTTOM_ALPHA) * 0.5)).abs() < EPS);
}

#[test]
fn rim_only_with_glass() {
    assert!(rim(&Outline::collapsed()).is_none());
    let o = Outline::expanded(View::Music);
    let (path, alpha) = rim(&o).expect("rim with glass");
    assert!((alpha - GLASS_RIM_ALPHA).abs() < EPS);
    assert!(matches!(path.first(), Some(Segment::MoveTo(_))));
    assert_symmetric(&path, o.center_x);
    assert_inside(&path, o.bounds());
}

#[test]
fn glass_rect_reports_band_rounded_to_half_pixel() {
    assert!(glass_rect(&Outline::collapsed()).is_none());
    assert!(
        glass_rect(&Outline {
            glass: 0.01,
            ..Outline::expanded(View::Home)
        })
        .is_none()
    );
    let g = glass_rect(&Outline::expanded(View::Home)).expect("glass");
    assert_eq!((g.x, g.y, g.w, g.h, g.r), (34.0, 77.0, 1312.0, 106.0, 30.0));
    for &view in View::ALL {
        let o = Outline::expanded(view);
        let g = glass_rect(&o).expect("expanded view has glass");
        assert!(g.y + g.h <= o.height + EPS, "{view:?}: {} > {}", g.y + g.h, o.height);
        assert!(
            (g.y + g.h).round() <= o.height.round(),
            "{view:?}: rounded bottom {} > {}",
            (g.y + g.h).round(),
            o.height.round()
        );
        assert!(
            g.x >= o.left() - 0.5 - EPS && g.x + g.w <= o.right() + 0.5 + EPS,
            "{view:?}: horizontal bounds {g:?} outside {:?}",
            o.bounds()
        );
    }
    let g = glass_rect(&Outline {
        center_x: 100.3,
        ..Outline::expanded(View::Tray)
    })
    .expect("glass");
    for v in [g.x, g.y, g.w, g.h, g.r] {
        assert_eq!((v * 2.0).fract(), 0.0, "{v} not on half pixel");
    }
}

#[test]
fn outline_lerp_and_tween_animate_whole_shape() {
    let a = Outline::collapsed();
    let b = Outline::expanded(View::Home);
    assert_eq!(Outline::lerp(a, b, 0.0), a);
    assert_eq!(Outline::lerp(a, b, 1.0), b);
    let mid = Outline::lerp(a, b, 0.5);
    assert_eq!(mid.width, (a.width + b.width) / 2.0);
    let t = Tween::settled(a).retarget(b).advance(1.0);
    assert_eq!(t.value(), b);
}

#[test]
fn hidden_outline_is_not_drawable_and_has_no_glass() {
    let o = Outline::hidden();
    assert!(!o.is_drawable());
    assert_eq!(o.center_x, SURFACE_WIDTH / 2.0);
    assert!(glass_rect(&o).is_none());
    assert!(Outline::collapsed().is_drawable());
    // Đang thu lên mép: dưới nửa px thì thôi vẽ.
    assert!(
        !Outline {
            height: 0.4,
            ..Outline::collapsed()
        }
        .is_drawable()
    );
}
