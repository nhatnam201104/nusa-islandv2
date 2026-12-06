use super::*;
use crate::feature::{ActivityKind, ActivityUpdate, FeatureId};

const MEDIA: FeatureId = FeatureId::Media;
const SYSTEM: FeatureId = FeatureId::System;
const CLIP: FeatureId = FeatureId::Clipboard;

fn long(on: bool) -> ActivityUpdate {
    ActivityUpdate {
        on,
        kind: ActivityKind::Long,
    }
}

fn short(ms: u32) -> ActivityUpdate {
    ActivityUpdate {
        on: true,
        kind: ActivityKind::Short { ms },
    }
}

fn off() -> ActivityUpdate {
    long(false)
}

/// Áp lần lượt `(feature, cập nhật, now_ms)`.
fn board(steps: &[(FeatureId, ActivityUpdate, u64)]) -> ActivityBoard {
    steps
        .iter()
        .fold(ActivityBoard::new(), |b, &(id, u, now)| b.apply(id, u, now))
}

#[test]
fn empty_board_has_no_holder_and_no_timer() {
    let b = ActivityBoard::new();
    assert_eq!(b.holder(0), None);
    assert_eq!(b.holder_is_short(0), None);
    assert_eq!(b.deadline(), None);
}

#[test]
fn long_activity_holds_without_a_timer() {
    let b = board(&[(MEDIA, long(true), 0)]);
    assert_eq!(b.holder(0), Some(MEDIA));
    assert_eq!(b.holder_is_short(0), Some(false));
    assert_eq!(b.deadline(), None);
}

#[test]
fn short_covers_long_then_hands_back_when_it_expires() {
    let b = board(&[(MEDIA, long(true), 0), (SYSTEM, short(1500), 100)]);
    assert_eq!(b.holder(100), Some(SYSTEM));
    assert_eq!(b.holder_is_short(100), Some(true));
    assert_eq!(b.deadline(), Some(1600));
    let b = b.expire(1599);
    assert_eq!(b.holder(1599), Some(SYSTEM));
    assert_eq!(b.holder_is_short(1599), Some(true));
    assert_eq!(b.holder_is_short(1600), Some(false));
    let b = b.expire(1600);
    assert_eq!(b.holder(1600), Some(MEDIA));
    assert_eq!(b.holder_is_short(1600), Some(false));
    assert_eq!(b.deadline(), None);
}

#[test]
fn newer_long_covers_a_live_short_and_hands_back_when_turned_off() {
    let b = board(&[(SYSTEM, short(1500), 0), (MEDIA, long(true), 100)]);
    assert_eq!(b.holder(100), Some(MEDIA));
    assert_eq!(
        b.deadline(),
        Some(1500),
        "the hidden short still needs its timer"
    );
    let b = b.apply(MEDIA, off(), 200);
    assert_eq!(b.holder(200), Some(SYSTEM));
    assert_eq!(b.expire(1500).holder(1500), None);
}

#[test]
fn newer_long_wins_and_older_long_returns() {
    let b = board(&[(MEDIA, long(true), 0), (CLIP, long(true), 10)]);
    assert_eq!(b.holder(10), Some(CLIP));
    assert_eq!(b.apply(CLIP, off(), 20).holder(20), Some(MEDIA));
}

#[test]
fn resending_long_on_keeps_the_order() {
    let b = board(&[
        (MEDIA, long(true), 0),
        (SYSTEM, long(true), 10),
        (MEDIA, long(true), 20),
    ]);
    assert_eq!(b.holder(20), Some(SYSTEM));
}

#[test]
fn each_short_on_is_a_new_event() {
    let b = board(&[
        (SYSTEM, short(1500), 0),
        (MEDIA, long(true), 10),
        (SYSTEM, short(1500), 20),
    ]);
    assert_eq!(
        b.holder(20),
        Some(SYSTEM),
        "pressing volume again shows the OSD again"
    );
    assert_eq!(b.deadline(), Some(1520), "deadline restarts");
}

#[test]
fn turning_off_a_covered_activity_does_not_change_the_holder() {
    let b = board(&[
        (MEDIA, long(true), 0),
        (SYSTEM, long(true), 10),
        (CLIP, long(true), 20),
        (SYSTEM, off(), 30),
    ]);
    assert_eq!(b.holder(30), Some(CLIP));
    assert_eq!(b.apply(CLIP, off(), 40).holder(40), Some(MEDIA));
}

#[test]
fn turning_off_an_absent_activity_changes_nothing() {
    let b = board(&[(MEDIA, long(true), 0)]);
    assert_eq!(b.apply(SYSTEM, off(), 10), b);
    let empty = ActivityBoard::new();
    assert_eq!(empty.apply(MEDIA, off(), 0), empty);
}

#[test]
fn expiry_is_exact_to_the_millisecond() {
    let b = board(&[(SYSTEM, short(1500), 1000)]);
    assert_eq!(b.holder(2499), Some(SYSTEM));
    assert_eq!(
        b.holder(2500),
        None,
        "holder() ignores entries already past due"
    );
    assert_eq!(b.expire(2499).deadline(), Some(2500));
    assert_eq!(b.expire(2500).deadline(), None);
}

#[test]
fn zero_length_short_never_holds() {
    let b = board(&[(SYSTEM, short(0), 50)]);
    assert_eq!(b.holder(50), None);
    assert_eq!(b.deadline(), None);
}

#[test]
fn updates_drop_entries_that_are_already_past_due() {
    let b = board(&[(SYSTEM, short(100), 0), (MEDIA, long(true), 200)]);
    assert_eq!(b.holder(200), Some(MEDIA));
    assert_eq!(
        b.deadline(),
        None,
        "no timer for an entry that already ran out"
    );
}

#[test]
fn switching_a_long_to_short_moves_it_on_top_with_a_deadline() {
    let b = board(&[
        (MEDIA, long(true), 0),
        (SYSTEM, long(true), 10),
        (MEDIA, short(500), 20),
    ]);
    assert_eq!(b.holder(20), Some(MEDIA));
    assert_eq!(b.deadline(), Some(520));
    assert_eq!(b.expire(520).holder(520), Some(SYSTEM));
}

#[test]
fn switching_a_live_short_to_long_drops_its_deadline() {
    let b = board(&[(SYSTEM, short(500), 0), (SYSTEM, long(true), 10)]);
    assert_eq!(b.holder(600), Some(SYSTEM));
    assert_eq!(b.deadline(), None);
}

#[test]
fn deadline_is_the_earliest_of_several_shorts() {
    let b = board(&[(SYSTEM, short(1500), 0), (CLIP, short(300), 100)]);
    assert_eq!(b.deadline(), Some(400));
    let b = b.expire(400);
    assert_eq!(b.holder(400), Some(SYSTEM));
    assert_eq!(b.deadline(), Some(1500));
}

#[test]
fn huge_times_do_not_overflow() {
    let now = u64::MAX - 10;
    let b = board(&[(SYSTEM, short(u32::MAX), now)]);
    assert_eq!(b.holder(now), Some(SYSTEM));
    assert_eq!(b.deadline(), Some(u64::MAX));
}

#[test]
fn default_is_the_empty_board() {
    assert_eq!(ActivityBoard::default(), ActivityBoard::new());
}

#[test]
fn holder_is_short_tracks_long_short_long_and_alone_expiry() {
    let solo = board(&[(SYSTEM, short(500), 100)]);
    assert_eq!(solo.holder_is_short(100), Some(true));
    assert_eq!(solo.holder_is_short(600), None);

    let stacked = board(&[(MEDIA, long(true), 0), (SYSTEM, short(500), 100)]);
    assert_eq!(stacked.holder_is_short(100), Some(true));
    assert_eq!(stacked.holder_is_short(600), Some(false));
    assert_eq!(stacked.apply(MEDIA, off(), 600).holder_is_short(600), None);
}
