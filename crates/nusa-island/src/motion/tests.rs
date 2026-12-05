use super::*;
use crate::metrics::{MOTION_DURATION_S, MOTION_EASE_POWER};

const EPS: f64 = 1e-9;

#[test]
fn ease_out_hits_endpoints_and_clamps() {
    assert_eq!(ease_out(0.0, 3.2), 0.0);
    assert_eq!(ease_out(1.0, 3.2), 1.0);
    assert_eq!(ease_out(-1.0, 3.2), 0.0);
    assert_eq!(ease_out(2.0, 3.2), 1.0);
    assert_eq!(ease_out(f64::NAN, 3.2), 0.0);
}

#[test]
fn ease_out_is_monotonic() {
    let samples: Vec<f64> = (0..=100)
        .map(|i| ease_out(f64::from(i) / 100.0, 3.2))
        .collect();
    assert!(samples.windows(2).all(|w| w[1] >= w[0]));
}

#[test]
fn settled_tween_rests_at_value() {
    let t = Tween::settled(232.0);
    assert_eq!(t.value(), 232.0);
    assert_eq!(t.target(), 232.0);
    assert!(t.is_resting());
}

#[test]
fn tween_reaches_target_exactly_after_duration() {
    let t = Tween::settled(0.0).retarget(100.0);
    assert!(!t.is_resting());
    assert_eq!(t.value(), 0.0);
    let done = t.advance(MOTION_DURATION_S);
    assert!(done.is_resting());
    assert_eq!(done.value(), 100.0);
}

#[test]
fn tween_never_overshoots_at_144_and_60_hz() {
    for hz in [144.0, 60.0] {
        let mut t = Tween::settled(232.0).retarget(1050.0);
        while !t.is_resting() {
            t = t.advance(1.0 / hz);
            assert!(
                (232.0..=1050.0).contains(&t.value()),
                "{hz} Hz: {}",
                t.value()
            );
        }
        assert_eq!(t.value(), 1050.0);
    }
}

/// Bề rộng notch đo từng khung trong video tham khảo (mở màn home, khung 42→55 @30 fps).
/// Video có khung lặp nên mỗi mốc lệch được ±1 khung; cho phép ±6 điểm %.
#[test]
fn tween_follows_reference_video_curve() {
    let video = [
        (0.100, 58.0),
        (0.133, 70.0),
        (0.200, 91.0),
        (0.300, 97.0),
        (0.400, 100.0),
    ];
    let start = Tween::settled(0.0).retarget(100.0);
    for (t_s, expected) in video {
        let got = start.advance(t_s).value();
        assert!(
            (got - expected).abs() <= 6.0,
            "t={t_s}s: got {got:.1}%, video {expected}%"
        );
    }
}

#[test]
fn accumulated_frames_land_exactly_on_rest() {
    // 58 khung 144 Hz cộng dồn lệch dưới 0,4 s một chút do làm tròn.
    let t = (0..58).fold(Tween::settled(0.0).retarget(1.0), |t, _| {
        t.advance(1.0 / 144.0)
    });
    assert!(t.is_resting());
    assert_eq!(t.value(), 1.0);
}

#[test]
fn advance_is_frame_rate_independent() {
    let start = Tween::settled(0.0).retarget(100.0);
    let one_step = start.advance(0.2);
    let many_steps = (0..48).fold(start, |t, _| t.advance(0.2 / 48.0));
    assert!((one_step.value() - many_steps.value()).abs() < 1e-6);
}

#[test]
fn huge_negative_or_nan_dt_is_safe() {
    let t = Tween::settled(0.0).retarget(10.0);
    assert_eq!(t.advance(5.0).value(), 10.0);
    assert_eq!(t.advance(-1.0), t);
    assert_eq!(t.advance(f64::NAN), t);
    assert_eq!(t.advance(f64::INFINITY).value(), 10.0);
}

#[test]
fn retarget_to_same_target_keeps_progress() {
    let t = Tween::settled(0.0).retarget(100.0).advance(0.1);
    assert_eq!(t.retarget(100.0), t);
}

#[test]
fn retarget_midway_starts_from_current_value() {
    let mid = Tween::settled(0.0).retarget(100.0).advance(0.1);
    let before = mid.value();
    let back = mid.retarget(0.0);
    assert!(
        (back.value() - before).abs() < EPS,
        "position must be continuous"
    );
    assert_eq!(back.target(), 0.0);
    assert_eq!(back.advance(MOTION_DURATION_S).value(), 0.0);
}

#[test]
fn with_curve_rejects_invalid_parameters() {
    let base = Tween::settled(0.0);
    assert_eq!(base.with_curve(0.0, 3.0), base);
    assert_eq!(base.with_curve(0.4, -1.0), base);
    assert_eq!(base.with_curve(f64::NAN, 3.0), base);
    let custom = base.with_curve(0.2, 2.0).retarget(1.0).advance(0.2);
    assert!(custom.is_resting());
}

#[test]
fn default_curve_comes_from_metrics() {
    let t = Tween::settled(0.0)
        .retarget(1.0)
        .advance(MOTION_DURATION_S / 2.0);
    assert!((t.value() - ease_out(0.5, MOTION_EASE_POWER)).abs() < EPS);
}

#[test]
fn fade_respects_delay_and_duration() {
    let f = Fade::new(0.2, 0.1);
    assert_eq!(f.value(), 0.0);
    assert!(!f.is_done());
    assert_eq!(f.advance(0.1).value(), 0.0);
    assert!((f.advance(0.2).value() - 0.5).abs() < EPS);
    let done = f.advance(0.3);
    assert_eq!(done.value(), 1.0);
    assert!(done.is_done());
}

#[test]
fn fade_with_zero_duration_finishes_immediately() {
    let f = Fade::new(0.0, 0.0);
    assert!(!f.is_done());
    assert!(f.advance(0.01).is_done());
    assert!(Fade::finished().is_done());
    assert_eq!(Fade::finished().value(), 1.0);
}

#[test]
fn fade_ignores_bad_dt() {
    let f = Fade::new(0.2, 0.0).advance(0.1);
    assert_eq!(f.advance(f64::NAN), f);
    assert_eq!(f.advance(-3.0), f);
}

#[test]
fn f64_lerp() {
    assert_eq!(f64::lerp(10.0, 20.0, 0.0), 10.0);
    assert_eq!(f64::lerp(10.0, 20.0, 0.5), 15.0);
    assert_eq!(f64::lerp(10.0, 20.0, 1.0), 20.0);
}
