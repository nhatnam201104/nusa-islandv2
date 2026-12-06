use super::*;
use crate::metrics::{SURFACE_WIDTH, TABBAR_GAP, TABBAR_HEIGHT, TABBAR_WIDTH, View};
use crate::protocol::{DockSize, Inbound, LogLevel, Monitor, OpenReason, Outbound, RevealReason};
use crate::shape::Outline;

fn hello(proto: u32) -> Inbound {
    Inbound::Hello {
        proto,
        monitor: Monitor {
            w: 1920,
            h: 1080,
            scale: 1.0,
        },
    }
}

fn state(expanded: bool, view: &str) -> Outbound {
    Outbound::State {
        expanded,
        view: view.to_owned(),
    }
}

fn run(model: Model, msgs: &[Inbound]) -> (Model, Vec<Outbound>) {
    msgs.iter().fold((model, Vec::new()), |(m, mut out), msg| {
        let (next, sent) = m.handle(msg);
        out.extend(sent);
        (next, out)
    })
}

const OPEN: Inbound = Inbound::Open {
    reason: OpenReason::Click,
};
const CLOSE: Inbound = Inbound::Close {
    reason: OpenReason::Click,
};
const TOGGLE: Inbound = Inbound::Toggle {
    reason: OpenReason::Key,
};
const REVEAL: Inbound = Inbound::Reveal {
    on: true,
    reason: RevealReason::Edge,
};
const CONCEAL: Inbound = Inbound::Reveal {
    on: false,
    reason: RevealReason::Edge,
};

#[test]
fn starts_hidden_and_visible_with_no_input() {
    let m = Model::new();
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(m.is_visible());
    assert!(m.input_rects().is_empty());
    assert!(!m.target_outline().is_drawable());
}

#[test]
fn hello_with_supported_proto_replies_ready() {
    let (_, out) = Model::new().handle(&hello(1));
    assert_eq!(
        out,
        vec![Outbound::Ready {
            proto: 1,
            version: env!("CARGO_PKG_VERSION").to_owned()
        }]
    );
}

#[test]
fn hello_with_unsupported_proto_logs_error() {
    let (_, out) = Model::new().handle(&hello(9));
    assert!(
        matches!(&out[..], [Outbound::Log { level: LogLevel::Error, msg }] if msg.contains('9'))
    );
}

#[test]
fn reveal_shows_collapsed_and_conceal_hides_again() {
    let (m, out) = run(Model::new(), &[REVEAL]);
    assert_eq!(m.mode(), Mode::Collapsed);
    assert_eq!(out, vec![state(false, "collapsed")]);
    assert_eq!(m.target_outline(), Outline::collapsed());
    let (m, out) = m.handle(&CONCEAL);
    assert_eq!(m.mode(), Mode::Hidden);
    assert_eq!(out, vec![state(false, "hidden")]);
}

#[test]
fn conceal_does_not_hide_an_expanded_panel() {
    let (m, _) = run(Model::new(), &[REVEAL, OPEN]);
    let (m, out) = m.handle(&CONCEAL);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert!(out.is_empty());
}

#[test]
fn repeated_messages_emit_state_only_on_change() {
    let (_, out) = run(Model::new(), &[REVEAL, REVEAL, OPEN, OPEN]);
    assert_eq!(out, vec![state(false, "collapsed"), state(true, "home")]);
}

#[test]
fn open_from_hidden_expands_directly() {
    let (m, out) = run(Model::new(), &[OPEN]);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);
    assert_eq!(m.target_outline(), Outline::expanded(View::Home));
}

#[test]
fn close_collapses_and_close_when_hidden_stays_hidden() {
    let (m, _) = run(Model::new(), &[OPEN]);
    let (m, out) = m.handle(&CLOSE);
    assert_eq!(m.mode(), Mode::Collapsed);
    assert_eq!(out, vec![state(false, "collapsed")]);
    let (m, out) = Model::new().handle(&CLOSE);
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());
}

#[test]
fn toggle_flips_between_expanded_and_collapsed() {
    let (m, _) = run(Model::new(), &[REVEAL, TOGGLE]);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    let (m, _) = m.handle(&TOGGLE);
    assert_eq!(m.mode(), Mode::Collapsed);
}

#[test]
fn click_expands_collapsed_only() {
    let (m, out) = Model::new().click();
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());
    let (m, _) = run(Model::new(), &[REVEAL]);
    let (m, out) = m.click();
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);
    let (again, out) = m.click();
    assert_eq!(again, m);
    assert!(out.is_empty());
}

#[test]
fn pointer_leave_collapses_expanded_only() {
    let (m, _) = run(Model::new(), &[OPEN]);
    let (m, out) = m.collapse_after_leave();
    assert_eq!(m.mode(), Mode::Collapsed);
    assert_eq!(out, vec![state(false, "collapsed")]);
    let (same, out) = m.collapse_after_leave();
    assert_eq!(same, m);
    assert!(out.is_empty());
}

#[test]
fn dock_turns_collapsed_into_capsule_and_back() {
    let size = DockSize { w: 300, h: 32 };
    let (m, out) = run(Model::new(), &[REVEAL, Inbound::Dock(Some(size))]);
    assert_eq!(out, vec![state(false, "collapsed")]);
    assert_eq!(m.target_outline(), Outline::docked(size));
    let (m, _) = m.handle(&Inbound::Dock(None));
    assert_eq!(m.target_outline(), Outline::collapsed());
}

#[test]
fn docked_and_expanded_uses_expanded_outline() {
    let (m, _) = run(
        Model::new(),
        &[Inbound::Dock(Some(DockSize { w: 300, h: 32 })), OPEN],
    );
    assert_eq!(m.target_outline(), Outline::expanded(View::Home));
}

#[test]
fn visible_flag_tracks_extension_layer() {
    let (m, out) = Model::new().handle(&Inbound::Visible { on: false });
    assert!(!m.is_visible());
    assert!(out.is_empty());
    let (m, _) = m.handle(&Inbound::Visible { on: true });
    assert!(m.is_visible());
}

#[test]
fn input_region_follows_target_shape_and_tab_bar() {
    let (collapsed, _) = run(Model::new(), &[REVEAL]);
    assert_eq!(collapsed.input_rects(), vec![Outline::collapsed().bounds()]);
    assert!(!collapsed.is_tabbar_shown());

    let (expanded, _) = run(Model::new(), &[OPEN]);
    let o = Outline::expanded(View::Home);
    assert!(expanded.is_tabbar_shown());
    assert_eq!(expanded.input_rects(), vec![o.bounds(), tabbar_rect(&o)]);
}

#[test]
fn tab_bar_sits_centered_below_the_panel() {
    let o = Outline::expanded(View::Music);
    let r = tabbar_rect(&o);
    assert_eq!((r.w, r.h), (TABBAR_WIDTH, TABBAR_HEIGHT));
    assert_eq!(r.x + r.w / 2.0, o.center_x);
    assert_eq!(r.y, o.height + TABBAR_GAP);
}

// ---------- Dải kính (S12: chỉ gửi khi đứng yên) ----------

#[test]
fn glass_is_reported_once_at_rest_and_cleared_while_animating() {
    let home = Outline::expanded(View::Home);
    let r = GlassReport::default();

    let (r, msg) = r.update(false, &home);
    assert_eq!(
        msg,
        Some(Outbound::Glass { rect: None }),
        "first report while animating"
    );
    let (r, msg) = r.update(false, &home);
    assert_eq!(msg, None, "no repeat while still animating");

    let (r, msg) = r.update(true, &home);
    let expected = crate::shape::glass_rect(&home);
    assert!(expected.is_some());
    assert_eq!(msg, Some(Outbound::Glass { rect: expected }));
    let (r, msg) = r.update(true, &home);
    assert_eq!(msg, None, "no repeat at rest");

    let (_, msg) = r.update(false, &home);
    assert_eq!(
        msg,
        Some(Outbound::Glass { rect: None }),
        "hide as soon as motion starts"
    );
}

#[test]
fn collapsed_at_rest_reports_no_glass() {
    let (r, msg) = GlassReport::default().update(true, &Outline::collapsed());
    assert_eq!(msg, Some(Outbound::Glass { rect: None }));
    let (_, msg) = r.update(false, &Outline::collapsed());
    assert_eq!(msg, None);
}

#[test]
fn hover_reports_only_changes() {
    let m = Model::new();
    let (m, out) = m.pointer(true);
    assert_eq!(out, vec![Outbound::Hover { on: true }]);
    let (m, out) = m.pointer(true);
    assert!(out.is_empty(), "duplicate enter must not be resent");
    let (m, out) = m.pointer(false);
    assert_eq!(out, vec![Outbound::Hover { on: false }]);
    assert!(!m.is_hovered());
}

#[test]
fn hiding_clears_hover() {
    // Ẩn thì vùng nhận click biến mất, GTK có thể không báo leave: tự coi như con trỏ đã rời.
    let reveal = |on| Inbound::Reveal {
        on,
        reason: RevealReason::Edge,
    };
    let (m, _) = run(Model::new(), &[reveal(true)]);
    let (m, _) = m.pointer(true);
    let (m, out) = m.handle(&reveal(false));
    assert!(!m.is_hovered());
    assert!(out.contains(&Outbound::Hover { on: false }));
    let (m, out) = m.pointer(false);
    assert!(out.is_empty());
    assert!(!m.is_hovered());
}

#[test]
fn hiding_the_layer_drops_to_hidden_even_when_expanded() {
    // Quyết định 7: overview/fullscreen ẩn notch. Khi layer hiện lại, notch không bật ra ở dạng mở rộng.
    let (m, _) = run(Model::new(), &[REVEAL, OPEN]);
    let (m, _) = m.pointer(true);
    let (m, out) = m.handle(&Inbound::Visible { on: false });
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(!m.is_visible());
    assert_eq!(
        out,
        vec![state(false, "hidden"), Outbound::Hover { on: false }]
    );
    let (m, out) = m.handle(&Inbound::Visible { on: true });
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());
}

#[test]
fn select_switches_view_while_expanded() {
    let (m, _) = run(Model::new(), &[REVEAL, OPEN]);
    let (m, out) = m.select(View::Music);
    assert_eq!(m.mode(), Mode::Expanded(View::Music));
    assert_eq!(
        out,
        [Outbound::State {
            expanded: true,
            view: "music".into()
        }]
    );
    let (_, out) = m.select(View::Music);
    assert!(out.is_empty(), "same view sends nothing");
}

#[test]
fn select_while_not_expanded_only_remembers_the_view() {
    for start in [Model::new(), run(Model::new(), &[REVEAL]).0] {
        let mode = start.mode();
        let (m, out) = start.select(View::Music);
        assert_eq!(m.mode(), mode, "select never opens the panel");
        assert!(out.is_empty());
        let (m, _) = run(m, &[REVEAL, OPEN]);
        assert_eq!(m.mode(), Mode::Expanded(View::Music));
    }
}

#[test]
fn feature_messages_do_not_touch_the_model() {
    let before = run(Model::new(), &[REVEAL]).0;
    let msg = Inbound::Feature(crate::feature::FeatureIn::Test {
        to: crate::feature::FeatureId::Media,
        n: 1,
    });
    let (after, out) = before.handle(&msg);
    assert_eq!(after, before);
    assert!(out.is_empty());
}

mod activity {
    use super::*;
    use crate::feature::{ActivityKind, ActivityUpdate, FeatureId};

    fn update(on: bool, kind: ActivityKind) -> ActivityUpdate {
        ActivityUpdate { on, kind }
    }

    const LONG_ON: ActivityUpdate = ActivityUpdate {
        on: true,
        kind: ActivityKind::Long,
    };
    const OFF: ActivityUpdate = ActivityUpdate {
        on: false,
        kind: ActivityKind::Long,
    };
    const LONG_MSG: Outbound = Outbound::Activity {
        on: true,
        kind: Some(ActivityKindWire::Long),
    };
    const SHORT_MSG: Outbound = Outbound::Activity {
        on: true,
        kind: Some(ActivityKindWire::Short),
    };
    const OFF_MSG: Outbound = Outbound::Activity {
        on: false,
        kind: None,
    };

    #[test]
    fn activity_message_tracks_kind_transitions_without_duplicates() {
        let (m, out) = Model::new().activity(FeatureId::Media, LONG_ON, 0);
        assert_eq!(out, [LONG_MSG]);
        // Another Long activity does not re-emit while kind remains Long.
        let (m, out) = m.activity(FeatureId::Clipboard, LONG_ON, 5);
        assert!(out.is_empty());
        // Long -> Short emits Short.
        let short = update(true, ActivityKind::Short { ms: 1500 });
        let (m, out) = m.activity(FeatureId::System, short, 10);
        assert_eq!(out, [SHORT_MSG]);
        // Another Short does not re-emit while kind remains Short.
        let (m, out) = m.activity(FeatureId::System, short, 15);
        assert!(out.is_empty());
        // Turning off covered Long keeps Short active without emitting.
        let (m, out) = m.activity(FeatureId::Clipboard, OFF, 20);
        assert!(out.is_empty());
        // Short expiring back to underlying Long emits Long.
        let (m, out) = m.expire_activity(1515);
        assert_eq!(out, [LONG_MSG]);
        // Turning off remaining Long emits Off.
        let (m, out) = m.activity(FeatureId::Media, OFF, 1520);
        assert_eq!(out, [OFF_MSG]);
        let (_, out) = m.expire_activity(1600);
        assert!(out.is_empty(), "no repeated off");
    }

    #[test]
    fn late_timer_still_reports_off_exactly_once() {
        let short = update(true, ActivityKind::Short { ms: 100 });
        let (m, _) = Model::new().activity(FeatureId::System, short, 0);
        let (m, out) = m.expire_activity(5000);
        assert_eq!(out, [OFF_MSG]);
        let (_, out) = m.activity(FeatureId::System, OFF, 5001);
        assert!(out.is_empty());
    }

    #[test]
    fn holder_and_deadline_come_from_the_board() {
        let (m, _) = Model::new().activity(FeatureId::Media, LONG_ON, 0);
        let short = update(true, ActivityKind::Short { ms: 1500 });
        let (m, _) = m.activity(FeatureId::System, short, 100);
        assert_eq!(m.activity_holder(100), Some(FeatureId::System));
        assert_eq!(m.activity_deadline(), Some(1600));
        let (m, _) = m.expire_activity(1600);
        assert_eq!(m.activity_holder(1600), Some(FeatureId::Media));
        assert_eq!(m.activity_deadline(), None);
    }

    #[test]
    fn activity_does_not_reveal_by_itself() {
        // Quyết định 10: extension quyết định hiện/ẩn, Rust chỉ báo.
        let (m, _) = Model::new().activity(FeatureId::Media, LONG_ON, 0);
        assert_eq!(m.mode(), Mode::Hidden);
    }

    #[test]
    fn hello_repeats_activity_while_on() {
        let (m, _) = Model::new().activity(FeatureId::Media, LONG_ON, 0);
        let (_, out) = m.handle(&hello(1));
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(matches!(out[0], Outbound::Ready { .. }));
        assert_eq!(out[1], LONG_MSG);

        let short = update(true, ActivityKind::Short { ms: 1500 });
        let (m, _) = m.activity(FeatureId::System, short, 10);
        let (_, out) = m.handle(&hello(1));
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(matches!(out[0], Outbound::Ready { .. }));
        assert_eq!(out[1], SHORT_MSG);
    }
}

mod content {
    use super::*;
    use crate::feature::{ActivityKind, ActivityUpdate, FeatureId};
    use crate::layout::Layer;

    const LONG_ON: ActivityUpdate = ActivityUpdate {
        on: true,
        kind: ActivityKind::Long,
    };
    const REVEAL: Inbound = Inbound::Reveal {
        on: true,
        reason: RevealReason::Edge,
    };

    fn everyone(_: FeatureId) -> bool {
        true
    }

    #[test]
    fn hidden_shows_no_content_even_with_activity() {
        let (m, _) = Model::new().activity(FeatureId::Media, LONG_ON, 0);
        assert_eq!(m.content_layer(0, everyone), None);
    }

    #[test]
    fn expanded_shows_its_view() {
        let (m, _) = run(Model::new(), &[OPEN]);
        assert_eq!(m.content_layer(0, everyone), Some(Layer::View(View::Home)));
        let (m, _) = m.select(View::Tray);
        assert_eq!(m.content_layer(0, everyone), Some(Layer::View(View::Tray)));
    }

    #[test]
    fn collapsed_shows_the_activity_holder_when_it_has_content() {
        let (m, _) = run(Model::new(), &[REVEAL]);
        assert_eq!(
            m.content_layer(0, everyone),
            None,
            "no activity: empty notch"
        );
        let (m, _) = m.activity(FeatureId::Media, LONG_ON, 0);
        assert_eq!(
            m.content_layer(0, everyone),
            Some(Layer::Collapsed(FeatureId::Media))
        );
        assert_eq!(m.content_layer(0, |_| false), None);
    }

    #[test]
    fn collapsed_outline_ignores_the_mode() {
        let (m, _) = run(Model::new(), &[OPEN]);
        assert_eq!(m.collapsed_outline(), Outline::collapsed());
        let dock = DockSize { w: 300, h: 32 };
        let (m, _) = run(m, &[Inbound::Dock(Some(dock))]);
        assert_eq!(m.collapsed_outline(), Outline::docked(dock));
    }

    #[test]
    fn wide_collapsed_activity_expands_target_and_input_rects_then_restores() {
        let mut widths = [None; FeatureId::COUNT];
        widths[FeatureId::System.index()] = Some(crate::metrics::OSD_COLLAPSED_WIDTH);
        let m = Model::new().with_collapsed_widths(widths);
        let (m, _) = run(m, &[REVEAL]);
        let (m, _) = m.activity(FeatureId::Media, LONG_ON, 0);
        assert_eq!(m.target_outline(), Outline::collapsed());

        let short = ActivityUpdate {
            on: true,
            kind: ActivityKind::Short { ms: 1500 },
        };
        let (m, _) = m.activity(FeatureId::System, short, 100);
        let expected_wide = Outline::collapsed_wide(crate::metrics::OSD_COLLAPSED_WIDTH);
        assert_eq!(m.target_outline(), expected_wide);
        assert_eq!(m.input_rects(), vec![expected_wide.bounds()]);
        // Lớp cũ (Media) giữ bề rộng chuẩn để không nhảy lúc cross-fade.
        assert_eq!(
            m.collapsed_outline_for(FeatureId::Media),
            Outline::collapsed()
        );
        assert_eq!(m.collapsed_outline_for(FeatureId::System), expected_wide);

        // Khi ghép thanh: OSD giữ nguyên cỡ viên nang để không tràn sang hai cụm bên của top bar.
        let dock = DockSize { w: 275, h: 32 };
        let (docked, _) = m.handle(&Inbound::Dock(Some(dock)));
        assert_eq!(docked.target_outline(), Outline::docked(dock));
        assert_eq!(docked.collapsed_outline_for(FeatureId::Media).width, 275.0);
        assert_eq!(docked.collapsed_outline_for(FeatureId::System).width, 275.0);

        // Hết hạn OSD -> co về Media 290 px (hoặc giữ 275 px khi ghép thanh).
        let (m, _) = m.expire_activity(1600);
        assert_eq!(m.target_outline(), Outline::collapsed());
        let (docked, _) = docked.expire_activity(1600);
        assert_eq!(docked.target_outline(), Outline::docked(dock));
    }
}

#[test]
fn click_at_expands_collapsed_and_switches_only_enabled_tabs() {
    let center_x = SURFACE_WIDTH / 2.0;
    let tabs = TabBar::new(&[View::Music]);
    let m = Model::new().with_tabs(tabs);
    let (same, out) = m.click_at(center_x, 16.0);
    assert_eq!(same.mode(), Mode::Hidden);
    assert!(out.is_empty());

    let (m, _) = run(m, &[REVEAL]);
    let (m, out) = m.click_at(center_x, 16.0);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);

    let panel = Outline::expanded(View::Home);
    let bar = tabs.rect(&panel);
    let slots = tabs.slots(View::Home);
    let slot_center = |idx: usize| (bar.x + slots[idx].rect.x + slots[idx].rect.w / 2.0, bar.y + bar.h / 2.0);

    // Tab Lịch mờ -> không đổi màn.
    let (cx, cy) = slot_center(2);
    assert!(!m.is_clickable_at(cx, cy));
    let (same, out) = m.click_at(cx, cy);
    assert_eq!(same.mode(), Mode::Expanded(View::Home));
    assert!(out.is_empty());

    // Tab Nhạc có chủ -> đổi sang màn nhạc.
    let (mx, my) = slot_center(1);
    assert!(m.is_clickable_at(mx, my));
    let (m, out) = m.click_at(mx, my);
    assert_eq!(m.mode(), Mode::Expanded(View::Music));
    assert_eq!(out, vec![state(true, "music")]);

    // Ngoài thanh tab trong panel -> không đổi màn.
    assert!(!m.is_clickable_at(center_x, 50.0));
    let (same, out) = m.click_at(center_x, 50.0);
    assert_eq!(same, m);
    assert!(out.is_empty());
}

#[test]
fn home_slots_inbound_updates_outline_and_user_change_emits_outbound() {
    let m = Model::new().with_available_home_slots(&[
        HomeSlot::Media,
        HomeSlot::Mixer,
        HomeSlot::Meters,
    ]);
    let (m, _) = run(m, &[OPEN]);
    assert_eq!(m.target_outline().width, 708.0);

    let (m, out) = m.handle(&Inbound::HomeSlots {
        slots: vec![HomeSlot::Media, HomeSlot::Meters],
    });
    assert!(out.is_empty(), "inbound home_slots must not echo outbound");
    assert_eq!(m.target_outline().width, 494.0);
    assert_eq!(m.input_rects()[0].w, 494.0 + 2.0 * crate::metrics::EXPANDED_EAR);

    let next = m.home_layout().remove_slot(HomeSlot::Media);
    let (m, out) = m.set_home_layout_from_user(next);
    assert_eq!(
        out,
        vec![Outbound::HomeSlots {
            slots: vec!["meters".into()]
        }]
    );
    assert_eq!(m.target_outline().width, crate::metrics::COLLAPSED.width);

    let (_, out) = m.set_home_layout_from_user(next);
    assert!(out.is_empty(), "unchanged layout sends nothing");
}

#[cfg(debug_assertions)]
#[test]
fn input_rects_grow_tab_bar_when_demo_tab_is_present() {
    let tabs = TabBar::new(&[View::Demo]);
    let (m, _) = run(Model::new().with_tabs(tabs), &[OPEN]);
    let rects = m.input_rects();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[1], tabs.rect(&Outline::expanded(View::Home)));
    assert!(rects[1].w > TABBAR_WIDTH);
}

#[test]
fn open_hover_is_guarded_against_pipe_race_and_non_collapsed_modes() {
    let open_hover = Inbound::Open {
        reason: OpenReason::Hover,
    };
    let open_key = Inbound::Open {
        reason: OpenReason::Key,
    };

    // Hidden + not hovered -> ignored.
    let (m, out) = Model::new().handle(&open_hover);
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());

    // Hidden even if pointer was somehow true -> ignored.
    let (hovered_hidden, _) = Model::new().pointer(true);
    let (m, out) = hovered_hidden.handle(&open_hover);
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());

    // Collapsed + !is_hovered (pipe race after pointer left) -> ignored.
    let (collapsed, _) = run(Model::new(), &[REVEAL]);
    let (m, out) = collapsed.handle(&open_hover);
    assert_eq!(m.mode(), Mode::Collapsed);
    assert!(out.is_empty());

    // Collapsed + is_hovered -> expands.
    let (hovered_collapsed, _) = collapsed.pointer(true);
    let (m, out) = hovered_collapsed.handle(&open_hover);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);

    // Expanded + is_hovered -> no-op.
    let (m, out) = m.handle(&open_hover);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert!(out.is_empty());

    // Reveal(false) clears hover -> subsequent Open(Hover) ignored.
    let (m, _) = run(hovered_collapsed, &[CONCEAL]);
    assert!(!m.is_hovered());
    let (m, out) = m.handle(&open_hover);
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());

    // Click and Key remain unconditional from Hidden and unhovered Collapsed.
    let (m, out) = Model::new().handle(&open_key);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);

    let (m, out) = collapsed.handle(&OPEN);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    assert_eq!(out, vec![state(true, "home")]);
}

#[test]
fn step_tab_switches_only_when_expanded_and_wraps_over_enabled_tabs() {
    let tabs = TabBar::new(&[View::Music, View::Files, View::Notifications]);
    let base = Model::new().with_tabs(tabs);

    // Đang ẩn hoặc thu gọn -> bỏ qua step_tab.
    let (m, out) = base.handle(&Inbound::StepTab {
        dir: crate::tabs::TabStep::Next,
    });
    assert_eq!(m.mode(), Mode::Hidden);
    assert!(out.is_empty());

    let (collapsed, _) = run(base, &[REVEAL]);
    let (m, out) = collapsed.step_tab(crate::tabs::TabStep::Prev);
    assert_eq!(m.mode(), Mode::Collapsed);
    assert!(out.is_empty());

    // Đang mở rộng: Home -> Music -> Files -> Notifications -> Home (bỏ qua các tab mờ).
    let (m, _) = run(base, &[OPEN]);
    let (m, out) = m.handle(&Inbound::StepTab {
        dir: crate::tabs::TabStep::Next,
    });
    assert_eq!(m.mode(), Mode::Expanded(View::Music));
    assert_eq!(out, vec![state(true, "music")]);

    let (m, _) = m.step_tab(crate::tabs::TabStep::Next);
    assert_eq!(m.mode(), Mode::Expanded(View::Files));
    let (m, _) = m.step_tab(crate::tabs::TabStep::Next);
    assert_eq!(m.mode(), Mode::Expanded(View::Notifications));
    let (m, _) = m.step_tab(crate::tabs::TabStep::Next);
    assert_eq!(m.mode(), Mode::Expanded(View::Home));
    let (m, _) = m.step_tab(crate::tabs::TabStep::Prev);
    assert_eq!(m.mode(), Mode::Expanded(View::Notifications));
}

#[test]
fn click_or_hover_open_during_notification_banner_opens_notifications_view() {
    use crate::feature::{ActivityKind, ActivityUpdate, FeatureId};

    let banner = ActivityUpdate {
        on: true,
        kind: ActivityKind::Short { ms: 3000 },
    };
    let (m, _) = run(Model::new(), &[REVEAL]);
    let (m, _) = m.activity(FeatureId::Notifications, banner, 100);
    assert_eq!(m.activity_holder(100), Some(FeatureId::Notifications));

    // Bấm hoặc hover mở khi banner thông báo đang giữ dạng thu gọn -> vào thẳng View::Notifications.
    let (clicked, out) = m.click_at(SURFACE_WIDTH / 2.0, 16.0);
    assert_eq!(clicked.mode(), Mode::Expanded(View::Notifications));
    assert_eq!(out, vec![state(true, "notifications")]);

    let (hovered, _) = m.pointer(true);
    let (opened, _) = hovered.handle(&Inbound::Open {
        reason: OpenReason::Hover,
    });
    assert_eq!(opened.mode(), Mode::Expanded(View::Notifications));

    // Khi đã hết hạn banner -> mở lại về last_view (Home).
    let (expired, _) = m.expire_activity(4000);
    let (fallback, _) = expired.click();
    assert_eq!(fallback.mode(), Mode::Expanded(View::Home));
}
