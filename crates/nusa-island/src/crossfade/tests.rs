use super::*;
use crate::metrics::{CONTENT_FADE_IN_S as IN, CONTENT_FADE_OUT_S as OUT};

const EPS: f64 = 1e-9;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Chạy từng bước nhỏ tới `t` giây, như frame clock.
fn run(mut f: CrossFade<char>, t: f64) -> CrossFade<char> {
    let step = 1.0 / 144.0;
    let mut left = t;
    while left > EPS {
        let dt = left.min(step);
        f = f.advance(dt);
        left -= dt;
    }
    f
}

#[test]
fn settled_shows_its_key_fully_and_rests() {
    let f = CrossFade::settled(Some('a'));
    assert_eq!(f.opacity('a'), 1.0);
    assert_eq!(f.members(), ['a']);
    assert!(f.is_resting());
    assert!(CrossFade::<char>::settled(None).members().is_empty());
}

#[test]
fn switching_fades_old_out_and_new_in_from_its_halfway_point() {
    let f = CrossFade::settled(Some('a')).retarget(Some('b'));
    assert_eq!(f.target(), Some('b'));
    assert_eq!(f.opacity('a'), 1.0);
    assert_eq!(f.opacity('b'), 0.0);
    assert_eq!(f.members(), ['b', 'a']);
    assert!(!f.is_resting());

    let half = run(f, OUT / 2.0);
    assert!(close(half.opacity('a'), 0.5));
    assert!(
        close(half.opacity('b'), 0.0),
        "new view waits for the halfway point"
    );

    let later = run(f, OUT / 2.0 + IN / 2.0);
    assert!(close(later.opacity('b'), 0.5));

    let gone = run(f, OUT + 0.001);
    assert_eq!(gone.opacity('a'), 0.0);
    assert_eq!(gone.members(), ['b'], "faded-out view leaves the tree");

    let done = run(f, OUT / 2.0 + IN);
    assert!(done.is_resting());
    assert_eq!(done.opacity('b'), 1.0);
}

#[test]
fn appearing_from_nothing_fades_in_at_once() {
    let f = CrossFade::settled(None).retarget(Some('a'));
    assert_eq!(f.opacity('a'), 0.0);
    assert!(close(run(f, IN / 2.0).opacity('a'), 0.5));
    assert!(run(f, IN).is_resting());
}

#[test]
fn disappearing_only_fades_out() {
    let f = CrossFade::settled(Some('a')).retarget(None);
    assert_eq!(f.target(), None);
    assert!(close(run(f, OUT / 2.0).opacity('a'), 0.5));
    let done = run(f, OUT);
    assert!(done.is_resting());
    assert!(done.members().is_empty());
}

#[test]
fn same_target_changes_nothing() {
    let f = run(CrossFade::settled(Some('a')).retarget(Some('b')), 0.05);
    assert_eq!(f.retarget(Some('b')), f);
}

#[test]
fn retarget_mid_fade_starts_the_partly_shown_view_from_where_it_is() {
    // a → b, b đã hiện được một phần, rồi → c.
    let f = run(CrossFade::settled(Some('a')).retarget(Some('b')), 0.2);
    let b = f.opacity('b');
    assert!(b > 0.0 && b < 1.0);
    let g = f.retarget(Some('c'));
    assert!(close(g.opacity('b'), b), "no jump");
    assert_eq!(g.opacity('c'), 0.0);
    assert_eq!(g.members(), ['c', 'b']);
    // b mờ hết sau OUT × b (cùng tốc độ như từ 1), c bắt đầu ở nửa quãng đó.
    assert!(close(run(g, OUT * b / 2.0).opacity('c'), 0.0));
    assert!(run(g, OUT * b / 2.0 + IN).is_resting());
}

#[test]
fn retarget_while_new_view_still_waits_keeps_the_old_one_fading() {
    let f = run(CrossFade::settled(Some('a')).retarget(Some('b')), 0.03);
    let a = f.opacity('a');
    let g = f.retarget(Some('c'));
    assert!(close(g.opacity('a'), a), "a keeps fading, b never showed");
    assert_eq!(g.members(), ['c', 'a']);
    // c chờ tới khi a đi được nửa đường (OUT / 2 tính từ lúc a bắt đầu mờ).
    assert!(close(run(g, OUT / 2.0 - 0.03 - 0.001).opacity('c'), 0.0));
    assert!(run(g, OUT / 2.0 - 0.03 + 0.01).opacity('c') > 0.0);
}

#[test]
fn going_back_to_the_view_that_is_fading_out_brings_it_back_smoothly() {
    let f = run(CrossFade::settled(Some('a')).retarget(Some('b')), 0.03);
    let a = f.opacity('a');
    let g = f.retarget(Some('a'));
    assert_eq!(g.target(), Some('a'));
    assert!(close(g.opacity('a'), a), "no flicker");
    assert_eq!(g.opacity('b'), 0.0);
    assert_eq!(g.members(), ['a'], "b never showed, so it is not kept");
    let done = run(g, IN);
    assert!(done.is_resting());
    assert_eq!(done.opacity('a'), 1.0);
}

#[test]
fn going_back_keeps_a_partly_shown_new_view_fading_out() {
    let f = run(CrossFade::settled(Some('a')).retarget(Some('b')), 0.1);
    let (a, b) = (f.opacity('a'), f.opacity('b'));
    assert!(b > 0.0);
    let g = f.retarget(Some('a'));
    assert!(close(g.opacity('a'), a));
    assert!(close(g.opacity('b'), b));
    assert_eq!(g.members(), ['a', 'b']);
}

#[test]
fn finish_jumps_to_the_target() {
    let f = CrossFade::settled(Some('a')).retarget(Some('b')).finish();
    assert!(f.is_resting());
    assert_eq!(f.members(), ['b']);
    assert_eq!(f.opacity('b'), 1.0);
}
