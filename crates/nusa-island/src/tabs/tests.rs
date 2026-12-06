use super::*;
use crate::metrics::{TABBAR_GAP, TABBAR_HEIGHT, TABBAR_ICON_STEP, TABBAR_WIDTH, View};
use crate::shape::Outline;

#[test]
fn fixed_tabs_follow_decision_q4_order() {
    let tabs = TabBar::empty();
    let slots = tabs.slots(View::Home);
    assert_eq!(slots.len(), 8);
    assert_eq!(
        slots.iter().map(|s| s.view).collect::<Vec<_>>(),
        [
            View::Home,
            View::Music,
            View::Calendar,
            View::Tray,
            View::Prompter,
            View::Ai,
            View::Files,
            View::Notifications,
        ]
    );
    assert_eq!(tabs.width(), TABBAR_WIDTH);
    assert!(!tabs.is_empty());
}

#[test]
fn home_is_always_enabled_and_unowned_tabs_are_disabled() {
    let tabs = TabBar::new(&[]);
    assert!(tabs.is_enabled(TabId::Home));
    for tab in TabId::FIXED.into_iter().skip(1) {
        assert!(!tabs.is_enabled(tab), "{tab:?} should be dimmed");
    }

    let with_music = TabBar::new(&[View::Music]);
    assert!(with_music.is_enabled(TabId::Home));
    assert!(with_music.is_enabled(TabId::Music));
    assert!(!with_music.is_enabled(TabId::Calendar));
}

#[test]
fn subviews_map_to_their_root_tab() {
    assert_eq!(tab_for_view(View::Home), TabId::Home);
    assert_eq!(tab_for_view(View::Music), TabId::Music);
    assert_eq!(tab_for_view(View::MusicOutput), TabId::Music);
    assert_eq!(tab_for_view(View::MusicLyrics), TabId::Music);
    assert_eq!(tab_for_view(View::MusicLyricsFull), TabId::Music);
    assert_eq!(tab_for_view(View::Calendar), TabId::Calendar);
    assert_eq!(tab_for_view(View::Tray), TabId::Tray);
    assert_eq!(tab_for_view(View::Prompter), TabId::Prompter);
    assert_eq!(tab_for_view(View::PrompterVoice), TabId::Prompter);
    assert_eq!(tab_for_view(View::Ai), TabId::Ai);
    assert_eq!(tab_for_view(View::Files), TabId::Files);
    assert_eq!(tab_for_view(View::Notifications), TabId::Notifications);

    let tabs = TabBar::new(&[View::Music]);
    let slots = tabs.slots(View::MusicOutput);
    assert!(slots[1].selected && slots[1].id == TabId::Music);
    assert_eq!(slots.iter().filter(|s| s.selected).count(), 1);
}

#[test]
fn slots_fill_capsule_with_padding_and_constant_pill_width() {
    let tabs = TabBar::new(&[View::Music]);
    let slots = tabs.slots(View::Home);
    assert_eq!(slots[0].rect.x, PADDING_X);
    let last = slots.last().unwrap();
    assert!((last.rect.x + last.rect.w + PADDING_X - tabs.width()).abs() < 1e-6);
    assert_eq!(slots[0].rect.h, PILL_HEIGHT);
    assert!((slots[0].rect.w - pt(80.5)).abs() < 1e-6);
    for s in &slots[1..] {
        assert_eq!(s.rect.w, TABBAR_ICON_STEP);
    }
}

#[test]
fn hit_test_accepts_enabled_tabs_and_ignores_dimmed_or_outside() {
    let panel = Outline::expanded(View::Home);
    let tabs = TabBar::new(&[View::Music]);
    let bar = tabs.rect(&panel);
    assert_eq!(
        (bar.w, bar.h, bar.y),
        (TABBAR_WIDTH, TABBAR_HEIGHT, panel.height + TABBAR_GAP)
    );
    let slots = tabs.slots(View::Home);
    let center_of = |slot: &TabSlot| (bar.x + slot.rect.x + slot.rect.w / 2.0, bar.y + bar.h / 2.0);

    // Tab Nhạc có chủ → bấm được, kể cả sát mép trên/dưới của thanh tab.
    let (mx, my) = center_of(&slots[1]);
    assert_eq!(tabs.hit_test(&panel, View::Home, mx, my), Some(View::Music));
    assert_eq!(
        tabs.hit_test(&panel, View::Home, mx, bar.y + 0.5),
        Some(View::Music)
    );

    // Tab Lịch mờ → bấm không có tác dụng.
    let (cx, cy) = center_of(&slots[2]);
    assert_eq!(tabs.hit_test(&panel, View::Home, cx, cy), None);

    // Ngoài thanh tab hoặc phần đệm hai đầu → None.
    assert_eq!(tabs.hit_test(&panel, View::Home, bar.x + 1.0, my), None);
    assert_eq!(tabs.hit_test(&panel, View::Home, bar.x - 1.0, my), None);
    assert_eq!(tabs.hit_test(&panel, View::Home, mx, bar.y - 1.0), None);
}

#[cfg(debug_assertions)]
#[test]
fn demo_tab_extends_width_only_when_owned() {
    let without = TabBar::new(&[]);
    assert!(!without.has_demo());
    assert_eq!(without.len(), 8);
    assert_eq!(without.width(), TABBAR_WIDTH);
    assert!(!without.is_enabled(TabId::Demo));

    let with = TabBar::new(&[View::Demo]);
    assert!(with.has_demo());
    assert_eq!(with.len(), 9);
    assert_eq!(with.width(), TABBAR_WIDTH + TABBAR_ICON_STEP);
    assert!(with.is_enabled(TabId::Demo));

    let panel = Outline::expanded(View::Home);
    let bar = with.rect(&panel);
    let slots = with.slots(View::Home);
    let demo_slot = slots.last().unwrap();
    assert_eq!(demo_slot.id, TabId::Demo);
    assert_eq!(
        with.hit_test(
            &panel,
            View::Home,
            bar.x + demo_slot.rect.x + demo_slot.rect.w / 2.0,
            bar.y + bar.h / 2.0,
        ),
        Some(View::Demo)
    );
}

#[test]
fn step_navigates_enabled_tabs_with_wrap_and_skips_dimmed() {
    // Chỉ có Home bật -> lùi hay tiến đều giữ Home.
    let single = TabBar::new(&[]);
    assert_eq!(single.step(View::Home, TabStep::Next), View::Home);
    assert_eq!(single.step(View::Home, TabStep::Prev), View::Home);

    // Prompter và Ai đang mờ -> bước qua thẳng giữa Tray <-> Files, và xoay vòng cuối <-> đầu.
    let tabs = TabBar::new(&[
        View::Music,
        View::Calendar,
        View::Tray,
        View::Files,
        View::Notifications,
    ]);
    assert_eq!(tabs.step(View::Tray, TabStep::Next), View::Files);
    assert_eq!(tabs.step(View::Files, TabStep::Prev), View::Tray);
    assert_eq!(tabs.step(View::Notifications, TabStep::Next), View::Home);
    assert_eq!(tabs.step(View::Home, TabStep::Prev), View::Notifications);
    // Màn con (MusicOutput) bước theo tab gốc Music.
    assert_eq!(tabs.step(View::MusicOutput, TabStep::Next), View::Calendar);
    assert_eq!(tabs.step(View::MusicOutput, TabStep::Prev), View::Home);
}
