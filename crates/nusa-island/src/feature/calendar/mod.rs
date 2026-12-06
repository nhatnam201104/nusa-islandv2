//! Feature `calendar` (Mốc 6a: Lịch tháng, sự kiện GNOME CalendarServer + SQLite,
//! dải tuần `HomeSlot::Week`, hẹn giờ Pomodoro `HomeSlot::Timer` & thông báo hết giờ dạng thu gọn).
//!
//! Quy tắc tài nguyên & tái nhập:
//! - Luôn thả mọi borrow `RefCell` trước khi gọi `Ports`, `service`, `eds`, hoặc listener `view/`.
//! - 0 timer lặp mỗi giây khi nhàn rỗi (`Idle` / `Paused` / `!visible` / đóng `Home`):
//!   chỉ đặt 1 one-shot `timeout_add_local_once(remaining_ms)` cho thời điểm kết thúc khi `Running`,
//!   và chỉ bật timer lặp `1000 ms` vẽ lại UI khi `phase == Running && visible && timer_slot_active`.
//! - Không ghi tiêu đề sự kiện ra log ở mức `Info+`.

mod db;
mod eds;
pub mod protocol;
mod service;
mod state;
mod timer;
mod view;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk::glib;

use self::db::default_db_path;
use self::eds::EdsService;
use self::protocol::{CalendarIn, TimerAction, TimerMode, TimerPhase};
use self::service::{CalendarDbService, DbJob};
use self::state::{CalendarDate, CalendarEffect, CalendarEvent, CalendarEventItem, CalendarState};
use super::{Contributions, Feature, FeatureId, FeatureIn, FeatureOut, HomeSlot, Ports, ViewTarget};
use crate::metrics::View;
use crate::protocol::LogLevel;

/// Tiền tố tên tin của feature: `calendar.<tên>` (nền chung Q1).
pub const PREFIX: &str = "calendar";

const UI_TICK_MS: u64 = 1000;

/// Trạng thái vòng đời hiển thị của feature `calendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::feature::calendar) struct CalendarLifecycle {
    pub visible: bool,
    pub calendar_active: bool,
    pub timer_slot_active: bool,
    pub week_slot_active: bool,
    pub collapsed_active: bool,
}

/// Ảnh chụp trạng thái Pomodoro dùng cho `HomeSlot::Timer` và `build_collapsed_bar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::calendar) struct TimerViewSnapshot {
    pub phase: TimerPhase,
    pub mode: TimerMode,
    pub focus_min: u16,
    pub break_min: u16,
    pub sound: bool,
    pub total_ms: u64,
    pub remaining_ms: u64,
    pub banner: Option<String>,
}

impl TimerViewSnapshot {
    fn from_state(state: &CalendarState, now_ms: i64) -> Self {
        Self {
            phase: state.timer.phase,
            mode: state.timer.mode,
            focus_min: state.timer.focus_min,
            break_min: state.timer.break_min,
            sound: state.timer.sound,
            total_ms: state.timer.total_ms,
            remaining_ms: state.timer.remaining_at(now_ms),
            banner: state.timer_banner.clone(),
        }
    }
}

/// Ảnh chụp dữ liệu lịch dùng cho `HomeSlot::Week` và `View::Calendar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::feature::calendar) struct CalendarViewSnapshot {
    pub today: CalendarDate,
    pub viewed_year: i32,
    pub viewed_month: u8,
    pub selected_date: CalendarDate,
    pub today_events: Vec<CalendarEventItem>,
    pub selected_events: Vec<CalendarEventItem>,
    pub month_event_days: HashSet<u8>,
    pub week_dots: [bool; 6],
    pub local_loaded: bool,
}

impl CalendarViewSnapshot {
    fn from_state(state: &CalendarState) -> Self {
        Self {
            today: state.today,
            viewed_year: state.viewed_year,
            viewed_month: state.viewed_month,
            selected_date: state.selected_date,
            today_events: state.events_for_day(state.today),
            selected_events: state.events_for_day(state.selected_date),
            month_event_days: state.event_days_in_viewed_month(),
            week_dots: state.week_strip_dots(),
            local_loaded: state.local_loaded,
        }
    }
}

type TimerListener = Rc<dyn Fn(&TimerViewSnapshot)>;
type CalendarListener = Rc<dyn Fn(&CalendarViewSnapshot)>;
type LifecycleListener = Rc<dyn Fn(CalendarLifecycle)>;

struct CalendarInner {
    state: CalendarState,
    ports: Option<Ports>,
    db_service: Option<Rc<CalendarDbService>>,
    eds_service: Option<Rc<EdsService>>,
    lifecycle: CalendarLifecycle,
    finish_timer: Option<glib::JoinHandle<()>>,
    ui_timer: Option<glib::JoinHandle<()>>,
    timer_listeners: Vec<TimerListener>,
    calendar_listeners: Vec<CalendarListener>,
    lifecycle_listeners: Vec<LifecycleListener>,
}

impl Default for CalendarInner {
    fn default() -> Self {
        Self {
            state: CalendarState::default(),
            ports: None,
            db_service: None,
            eds_service: None,
            lifecycle: CalendarLifecycle {
                visible: true,
                ..CalendarLifecycle::default()
            },
            finish_timer: None,
            ui_timer: None,
            timer_listeners: Vec::new(),
            calendar_listeners: Vec::new(),
            lifecycle_listeners: Vec::new(),
        }
    }
}

impl Drop for CalendarInner {
    fn drop(&mut self) {
        if let Some(handle) = self.finish_timer.take() {
            handle.abort();
        }
        if let Some(handle) = self.ui_timer.take() {
            handle.abort();
        }
    }
}

/// Điều kiện bật timer lặp `1000 ms` vẽ lại đồng hồ: CHỈ khi đang chạy, layer hiện và ô `Timer` đang hiện.
pub(in crate::feature::calendar) fn should_run_ui_timer(
    phase: TimerPhase,
    lc: CalendarLifecycle,
) -> bool {
    phase == TimerPhase::Running && lc.visible && lc.timer_slot_active
}

/// Feature Lịch tháng, dải tuần và đồng hồ Pomodoro (Mốc 6a).
#[derive(Clone, Default)]
pub struct Calendar {
    inner: Rc<RefCell<CalendarInner>>,
}

impl Calendar {
    pub fn new() -> Self {
        Self::default()
    }

    pub(in crate::feature::calendar) fn timer_snapshot(&self) -> TimerViewSnapshot {
        let now = now_monotonic_ms();
        TimerViewSnapshot::from_state(&self.inner.borrow().state, now)
    }

    pub(in crate::feature::calendar) fn calendar_snapshot(&self) -> CalendarViewSnapshot {
        CalendarViewSnapshot::from_state(&self.inner.borrow().state)
    }

    pub(in crate::feature::calendar) fn lifecycle(&self) -> CalendarLifecycle {
        self.inner.borrow().lifecycle
    }

    pub(in crate::feature::calendar) fn on_timer_change(
        &self,
        cb: impl Fn(&TimerViewSnapshot) + 'static,
    ) {
        self.inner.borrow_mut().timer_listeners.push(Rc::new(cb));
    }

    pub(in crate::feature::calendar) fn on_calendar_change(
        &self,
        cb: impl Fn(&CalendarViewSnapshot) + 'static,
    ) {
        self.inner
            .borrow_mut()
            .calendar_listeners
            .push(Rc::new(cb));
    }

    pub(in crate::feature::calendar) fn on_lifecycle_change(
        &self,
        cb: impl Fn(CalendarLifecycle) + 'static,
    ) {
        self.inner
            .borrow_mut()
            .lifecycle_listeners
            .push(Rc::new(cb));
    }

    pub(in crate::feature::calendar) fn set_timer_mode(&self, mode: TimerMode) {
        dispatch_event(&self.inner, CalendarEvent::TimerSetMode(mode));
    }

    pub(in crate::feature::calendar) fn set_timer_minutes(&self, minutes: u16) {
        dispatch_event(&self.inner, CalendarEvent::TimerSetMinutes(minutes));
    }

    pub(in crate::feature::calendar) fn send_timer_cmd(&self, action: TimerAction) {
        dispatch_event(&self.inner, CalendarEvent::TimerCmd(action));
    }

    pub(in crate::feature::calendar) fn toggle_timer_sound(&self) {
        dispatch_event(&self.inner, CalendarEvent::TimerToggleSound);
    }

    pub(in crate::feature::calendar) fn select_date(&self, date: CalendarDate) {
        dispatch_event(&self.inner, CalendarEvent::SelectDate(date));
    }

    pub(in crate::feature::calendar) fn navigate_month(&self, delta: i32) {
        dispatch_event(&self.inner, CalendarEvent::NavigateMonth(delta));
    }

    pub(in crate::feature::calendar) fn add_local_event(
        &self,
        title: String,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
    ) {
        dispatch_event(
            &self.inner,
            CalendarEvent::AddEvent {
                title,
                start_ts,
                end_ts,
                all_day,
            },
        );
    }

    pub(in crate::feature::calendar) fn delete_local_event(&self, id: i64) {
        dispatch_event(&self.inner, CalendarEvent::DeleteLocalEvent(id));
    }

    pub(in crate::feature::calendar) fn select_calendar_view(&self) {
        let ports = { self.inner.borrow().ports.clone() };
        if let Some(p) = ports {
            (p.select)(View::Calendar);
        }
    }

    fn start_with_db_path(&self, ports: Ports, db_path: PathBuf, start_eds: bool) {
        let (should_init, sync_eds, range, initial_timer_wire) = {
            let mut guard = self.inner.borrow_mut();
            guard.ports = Some(ports.clone());
            guard.lifecycle.visible = true;
            let init = guard.db_service.is_none()
                && glib::MainContext::ref_thread_default().is_owner();
            let range = guard.state.current_eds_range();
            let wire = guard.state.timer.to_wire(now_monotonic_ms());
            (init, guard.state.sync_eds, range, wire)
        };

        // Gửi trạng thái khởi tạo `ready` ngay sau khi bắt tay.
        (ports.send)(FeatureOut::Calendar(initial_timer_wire));

        if !should_init {
            return;
        }

        let weak_db_ev: Weak<RefCell<CalendarInner>> = Rc::downgrade(&self.inner);
        let weak_db_log: Weak<RefCell<CalendarInner>> = Rc::downgrade(&self.inner);
        let db_svc = Rc::new(CalendarDbService::new(
            db_path,
            Rc::new(move |ev| {
                if let Some(inner) = weak_db_ev.upgrade() {
                    dispatch_event(&inner, ev);
                }
            }),
            Rc::new(move |lvl, msg| {
                if let Some(inner) = weak_db_log.upgrade() {
                    emit_log(&inner, lvl, msg);
                }
            }),
        ));
        self.inner.borrow_mut().db_service = Some(Rc::clone(&db_svc));
        db_svc.enqueue(DbJob::Load);

        if start_eds && sync_eds {
            ensure_eds_started(&self.inner, Some(range));
        }
    }

    #[cfg(test)]
    fn has_finish_timer(&self) -> bool {
        self.inner.borrow().finish_timer.is_some()
    }

    #[cfg(test)]
    fn has_ui_timer(&self) -> bool {
        self.inner.borrow().ui_timer.is_some()
    }
}

impl Feature for Calendar {
    fn id(&self) -> FeatureId {
        FeatureId::Calendar
    }

    fn contributions(&self) -> Contributions {
        Contributions {
            views: vec![View::Calendar],
            home_slots: vec![HomeSlot::Timer, HomeSlot::Week],
            collapsed: true,
        }
    }

    fn start(&self, ports: Ports) {
        self.start_with_db_path(ports, default_db_path(), true);
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Calendar(cal_msg) = msg else {
            return;
        };
        let event = match cal_msg {
            CalendarIn::Config {
                sync_eds,
                focus_min,
                break_min,
                sound,
            } => CalendarEvent::SetConfig {
                sync_eds: *sync_eds,
                focus_min: *focus_min,
                break_min: *break_min,
                sound: *sound,
            },
            CalendarIn::TimerCmd { action } => CalendarEvent::TimerCmd(*action),
            CalendarIn::AddEvent {
                title,
                start_ts,
                end_ts,
                all_day,
            } => CalendarEvent::AddEvent {
                title: title.clone(),
                start_ts: *start_ts,
                end_ts: *end_ts,
                all_day: *all_day,
            },
            CalendarIn::DeleteEvent { id } => CalendarEvent::DeleteLocalEvent(*id),
        };
        dispatch_event(&self.inner, event);
    }

    fn set_visible(&self, on: bool) {
        let (changed, lifecycle, listeners) = {
            let mut guard = self.inner.borrow_mut();
            if guard.lifecycle.visible == on {
                return;
            }
            guard.lifecycle.visible = on;
            (true, guard.lifecycle, guard.lifecycle_listeners.clone())
        };
        if changed {
            sync_ui_timer(&self.inner);
            for cb in listeners {
                cb(lifecycle);
            }
            if on {
                dispatch_event(&self.inner, CalendarEvent::RefreshToday(CalendarDate::today_local()));
            }
        }
    }

    fn set_active(&self, target: ViewTarget, on: bool) {
        let (changed, lifecycle, listeners, refresh_timer, refresh_today, eds_refresh) = {
            let mut guard = self.inner.borrow_mut();
            let slot = match target {
                ViewTarget::View(View::Calendar) => &mut guard.lifecycle.calendar_active,
                ViewTarget::HomeSlot(HomeSlot::Timer) => &mut guard.lifecycle.timer_slot_active,
                ViewTarget::HomeSlot(HomeSlot::Week) => &mut guard.lifecycle.week_slot_active,
                ViewTarget::Collapsed => &mut guard.lifecycle.collapsed_active,
                _ => return,
            };
            if *slot == on {
                return;
            }
            *slot = on;
            let refresh_timer = on && target == ViewTarget::HomeSlot(HomeSlot::Timer);
            let refresh_today = on
                && matches!(
                    target,
                    ViewTarget::View(View::Calendar) | ViewTarget::HomeSlot(HomeSlot::Week)
                );
            let eds_refresh = if on && target == ViewTarget::View(View::Calendar) && guard.state.sync_eds {
                Some((guard.state.current_eds_range(), guard.eds_service.clone()))
            } else {
                None
            };
            (
                true,
                guard.lifecycle,
                guard.lifecycle_listeners.clone(),
                refresh_timer,
                refresh_today,
                eds_refresh,
            )
        };

        if changed {
            sync_ui_timer(&self.inner);
            for cb in listeners {
                cb(lifecycle);
            }
        }
        if refresh_timer {
            notify_timer_listeners(&self.inner);
        }
        if refresh_today {
            dispatch_event(&self.inner, CalendarEvent::RefreshToday(CalendarDate::today_local()));
        }
        if let Some(((since, until), Some(eds))) = eds_refresh {
            eds.set_time_range(since, until, false);
        }
    }

    fn build_view(&self, view: View) -> Option<gtk::Widget> {
        view::build_view(self, view)
    }

    fn build_home_slot(&self, slot: HomeSlot) -> Option<gtk::Widget> {
        view::build_home_slot(self, slot)
    }

    fn build_collapsed_bar(&self) -> Option<gtk::Widget> {
        Some(view::build_collapsed_bar(self))
    }
}

fn dispatch_event(inner: &Rc<RefCell<CalendarInner>>, event: CalendarEvent) {
    let now_ms = now_monotonic_ms();
    let wall_ms = now_wall_ms();
    let is_config_event = matches!(event, CalendarEvent::SetConfig { .. });

    let (
        effects,
        ports,
        db_service,
        eds_service,
        sync_eds_now,
        eds_range,
        timer_snap,
        timer_listeners,
        cal_snap,
        cal_listeners,
    ) = {
        let mut guard = inner.borrow_mut();
        let prev = std::mem::take(&mut guard.state);
        let (next, effects) = prev.apply(event, now_ms, wall_ms);
        let notify_timer = effects
            .iter()
            .any(|fx| matches!(fx, CalendarEffect::NotifyTimerViews));
        let notify_cal = effects
            .iter()
            .any(|fx| matches!(fx, CalendarEffect::NotifyCalendarViews));

        let timer_snap = notify_timer.then(|| TimerViewSnapshot::from_state(&next, now_ms));
        let timer_listeners = if notify_timer {
            guard.timer_listeners.clone()
        } else {
            Vec::new()
        };
        let cal_snap = notify_cal.then(|| CalendarViewSnapshot::from_state(&next));
        let cal_listeners = if notify_cal {
            guard.calendar_listeners.clone()
        } else {
            Vec::new()
        };
        let sync_eds_now = next.sync_eds;
        let eds_range = next.current_eds_range();
        guard.state = next;

        (
            effects,
            guard.ports.clone(),
            guard.db_service.clone(),
            guard.eds_service.clone(),
            sync_eds_now,
            eds_range,
            timer_snap,
            timer_listeners,
            cal_snap,
            cal_listeners,
        )
    };

    if is_config_event {
        if !sync_eds_now && eds_service.is_some() {
            inner.borrow_mut().eds_service = None;
            if let Some(ref p) = ports {
                (p.log)(LogLevel::Debug, "calendar EDS sync disabled".to_owned());
            }
        } else if sync_eds_now
            && eds_service.is_none()
            && db_service.is_some()
            && glib::MainContext::ref_thread_default().is_owner()
        {
            ensure_eds_started(inner, Some(eds_range));
        }
    }

    for effect in effects {
        match effect {
            CalendarEffect::DbInsert {
                title,
                start_ts,
                end_ts,
                all_day,
                created_at_ms,
            } => {
                if let Some(ref svc) = db_service {
                    svc.enqueue(DbJob::Insert {
                        title,
                        start_ts,
                        end_ts,
                        all_day,
                        created_at_ms,
                    });
                }
            }
            CalendarEffect::DbDelete(id) => {
                if let Some(ref svc) = db_service {
                    svc.enqueue(DbJob::Delete(id));
                }
            }
            CalendarEffect::EdsSetTimeRange {
                since,
                until,
                force_reload,
            } => {
                let eds = { inner.borrow().eds_service.clone() };
                if let Some(eds) = eds {
                    eds.set_time_range(since, until, force_reload);
                }
            }
            CalendarEffect::SendOut(out) => {
                if let Some(ref p) = ports {
                    (p.send)(FeatureOut::Calendar(out));
                }
            }
            CalendarEffect::ScheduleFinishTimer { delay_ms } => {
                schedule_finish_timer(inner, delay_ms);
            }
            CalendarEffect::CancelFinishTimer => {
                cancel_finish_timer(inner);
            }
            CalendarEffect::Activity(update) => {
                if let Some(ref p) = ports {
                    (p.activity)(update);
                }
            }
            CalendarEffect::SyncUiTimer => {
                sync_ui_timer(inner);
            }
            CalendarEffect::NotifyTimerViews | CalendarEffect::NotifyCalendarViews => {}
        }
    }

    if let Some(ref snap) = timer_snap {
        for cb in timer_listeners {
            cb(snap);
        }
    }
    if let Some(ref snap) = cal_snap {
        for cb in cal_listeners {
            cb(snap);
        }
    }
}

fn ensure_eds_started(inner: &Rc<RefCell<CalendarInner>>, initial_range: Option<(i64, i64)>) {
    if !glib::MainContext::ref_thread_default().is_owner() {
        return;
    }
    let already = { inner.borrow().eds_service.is_some() };
    if already {
        return;
    }
    let weak_ev: Weak<RefCell<CalendarInner>> = Rc::downgrade(inner);
    let weak_log: Weak<RefCell<CalendarInner>> = Rc::downgrade(inner);
    let eds = Rc::new(EdsService::start(
        initial_range,
        Rc::new(move |ev| {
            if let Some(inner) = weak_ev.upgrade() {
                dispatch_event(&inner, ev);
            }
        }),
        Rc::new(move |lvl, msg| {
            if let Some(inner) = weak_log.upgrade() {
                emit_log(&inner, lvl, msg);
            }
        }),
    ));
    inner.borrow_mut().eds_service = Some(eds);
}

fn cancel_finish_timer(inner: &Rc<RefCell<CalendarInner>>) {
    let prev = { inner.borrow_mut().finish_timer.take() };
    if let Some(handle) = prev {
        handle.abort();
    }
}

fn schedule_finish_timer(inner: &Rc<RefCell<CalendarInner>>, delay_ms: u64) {
    cancel_finish_timer(inner);
    let ctx = glib::MainContext::ref_thread_default();
    if !ctx.is_owner() {
        return;
    }
    let weak = Rc::downgrade(inner);
    let handle = ctx.spawn_local(async move {
        glib::timeout_future(Duration::from_millis(delay_ms)).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        inner.borrow_mut().finish_timer = None;
        dispatch_event(&inner, CalendarEvent::TimerComplete);
    });
    inner.borrow_mut().finish_timer = Some(handle);
}

fn sync_ui_timer(inner: &Rc<RefCell<CalendarInner>>) {
    let (should_run, has_timer) = {
        let guard = inner.borrow();
        (
            should_run_ui_timer(guard.state.timer.phase, guard.lifecycle),
            guard.ui_timer.is_some(),
        )
    };

    if should_run && !has_timer {
        let ctx = glib::MainContext::ref_thread_default();
        if !ctx.is_owner() {
            return;
        }
        let weak = Rc::downgrade(inner);
        let handle = ctx.spawn_local(async move {
            loop {
                glib::timeout_future(Duration::from_millis(UI_TICK_MS)).await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                let keep = {
                    let guard = inner.borrow();
                    should_run_ui_timer(guard.state.timer.phase, guard.lifecycle)
                };
                if !keep {
                    inner.borrow_mut().ui_timer = None;
                    break;
                }
                notify_timer_listeners(&inner);
            }
        });
        inner.borrow_mut().ui_timer = Some(handle);
    } else if !should_run && has_timer {
        let prev = { inner.borrow_mut().ui_timer.take() };
        if let Some(handle) = prev {
            handle.abort();
        }
    }
}

fn notify_timer_listeners(inner: &Rc<RefCell<CalendarInner>>) {
    let now_ms = now_monotonic_ms();
    let (snap, listeners) = {
        let guard = inner.borrow();
        (
            TimerViewSnapshot::from_state(&guard.state, now_ms),
            guard.timer_listeners.clone(),
        )
    };
    for cb in listeners {
        cb(&snap);
    }
}

fn emit_log(inner: &Rc<RefCell<CalendarInner>>, level: LogLevel, msg: String) {
    let ports = { inner.borrow().ports.clone() };
    if let Some(p) = ports {
        (p.log)(level, msg);
    }
}

fn now_monotonic_ms() -> i64 {
    glib::monotonic_time() / 1000
}

fn now_wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::calendar::protocol::CalendarOut;
    use crate::feature::{ActivityKind, ActivityUpdate};
    use std::fs;

    struct TestPorts {
        ports: Ports,
        sent: Rc<RefCell<Vec<FeatureOut>>>,
        acts: Rc<RefCell<Vec<ActivityUpdate>>>,
        selected: Rc<RefCell<Vec<View>>>,
        logs: Rc<RefCell<Vec<(LogLevel, String)>>>,
    }

    fn make_ports() -> TestPorts {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let acts = Rc::new(RefCell::new(Vec::new()));
        let selected = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::new(RefCell::new(Vec::new()));
        let (s, a, sel, l) = (
            Rc::clone(&sent),
            Rc::clone(&acts),
            Rc::clone(&selected),
            Rc::clone(&logs),
        );
        let ports = Ports {
            send: Rc::new(move |m| s.borrow_mut().push(m)),
            log: Rc::new(move |lvl, m| l.borrow_mut().push((lvl, m))),
            activity: Rc::new(move |u| a.borrow_mut().push(u)),
            select: Rc::new(move |v| sel.borrow_mut().push(v)),
        };
        TestPorts {
            ports,
            sent,
            acts,
            selected,
            logs,
        }
    }

    #[test]
    fn contributions_and_reentrant_callbacks_are_safe() {
        let cal = Calendar::new();
        let c = cal.contributions();
        assert_eq!(c.views, vec![View::Calendar]);
        assert_eq!(c.home_slots, vec![HomeSlot::Timer, HomeSlot::Week]);
        assert!(c.collapsed);
        assert_eq!(cal.collapsed_width(), None);

        let TestPorts {
            ports,
            sent,
            acts,
            selected,
            logs,
        } = make_ports();
        let cal_c = cal.clone();
        let reentrant_ports = Ports {
            send: Rc::new(move |msg| {
                let _ = cal_c.timer_snapshot();
                let _ = cal_c.calendar_snapshot();
                let _ = cal_c.lifecycle();
                (ports.send)(msg);
            }),
            log: ports.log,
            activity: ports.activity,
            select: ports.select,
        };
        cal.inner.borrow_mut().ports = Some(reentrant_ports);

        let lc_count = Rc::new(RefCell::new(0usize));
        let lc_cb = Rc::clone(&lc_count);
        let cal_lc = cal.clone();
        cal.on_lifecycle_change(move |_| {
            *lc_cb.borrow_mut() += 1;
            let _ = cal_lc.lifecycle();
        });

        cal.set_active(ViewTarget::View(View::Calendar), true);
        cal.set_active(ViewTarget::View(View::Calendar), true); // no-op
        cal.set_active(ViewTarget::HomeSlot(HomeSlot::Timer), true);
        cal.set_visible(false);
        cal.set_visible(false); // no-op
        assert_eq!(*lc_count.borrow(), 3);

        cal.select_calendar_view();
        assert_eq!(*selected.borrow(), vec![View::Calendar]);

        cal.on_message(&FeatureIn::Calendar(CalendarIn::Config {
            sync_eds: false,
            focus_min: 15,
            break_min: 3,
            sound: false,
        }));
        assert!(matches!(
            sent.borrow().last(),
            Some(FeatureOut::Calendar(CalendarOut::TimerState {
                phase: TimerPhase::Idle,
                total_ms: 900_000,
                ..
            }))
        ));
        assert!(acts.borrow().is_empty());
        assert!(logs.borrow().iter().all(|(lvl, _)| *lvl == LogLevel::Debug));
    }

    #[test]
    fn timer_scheduling_runs_zero_repeating_timers_when_idle_hidden_or_inactive() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("nusa-cal-mod-{}-{nanos}", std::process::id()));
        let db_path = dir.join("calendar.db");

        let ctx = glib::MainContext::new();
        let cal = Calendar::new();
        let TestPorts {
            ports,
            sent,
            acts,
            logs,
            ..
        } = make_ports();

        ctx.with_thread_default(|| {
            let main_loop = glib::MainLoop::new(Some(&ctx), false);
            cal.start_with_db_path(ports, db_path, false);

            // Vừa start: Idle -> 0 finish timer, 0 UI timer.
            assert!(!cal.has_finish_timer());
            assert!(!cal.has_ui_timer());

            // Start khi đóng Home (timer_slot_active == false) -> có 1 finish_timer, 0 ui_timer!
            cal.send_timer_cmd(TimerAction::Start);
            assert!(cal.has_finish_timer());
            assert!(!cal.has_ui_timer());

            // Mở Home (timer_slot_active == true, visible == true) -> bật ui_timer.
            cal.set_active(ViewTarget::HomeSlot(HomeSlot::Timer), true);
            assert!(cal.has_ui_timer());

            // Ẩn layer (visible == false) -> tắt ui_timer ngay, vẫn giữ finish_timer.
            cal.set_visible(false);
            assert!(!cal.has_ui_timer());
            assert!(cal.has_finish_timer());

            // Hiện lại + Pause -> tắt cả ui_timer lẫn finish_timer.
            cal.set_visible(true);
            assert!(cal.has_ui_timer());
            cal.send_timer_cmd(TimerAction::Pause);
            assert!(!cal.has_ui_timer());
            assert!(!cal.has_finish_timer());

            // Resume -> bật cả finish_timer và ui_timer; đóng Home -> tắt ui_timer.
            cal.send_timer_cmd(TimerAction::Resume);
            assert!(cal.has_finish_timer());
            assert!(cal.has_ui_timer());
            cal.set_active(ViewTarget::HomeSlot(HomeSlot::Timer), false);
            assert!(!cal.has_ui_timer());
            assert!(cal.has_finish_timer());

            // Giả lập hết giờ TimerComplete -> về Idle, phát TimerDone + Activity Short(3000) + TimerState.
            dispatch_event(&cal.inner, CalendarEvent::TimerComplete);
            assert!(!cal.has_finish_timer());
            assert!(!cal.has_ui_timer());
            assert_eq!(
                cal.timer_snapshot().banner.as_deref(),
                Some("Hết giờ Tập trung!")
            );

            // Kiểm tra AddEvent / DeleteEvent qua SQLite thật.
            cal.on_message(&FeatureIn::Calendar(CalendarIn::AddEvent {
                title: "Sự kiện bí mật".into(),
                start_ts: 1_700_000_000,
                end_ts: 1_700_003_600,
                all_day: false,
            }));

            let cal_c = cal.clone();
            let ml = main_loop.clone();
            let ml_timeout = main_loop.clone();
            let logs_diag = Rc::clone(&logs);
            ctx.spawn_local(async move {
                glib::timeout_future(Duration::from_secs(5)).await;
                ml_timeout.quit();
            });
            ctx.spawn_local(async move {
                for _ in 0..100 {
                    if cal_c.inner.borrow().state.local_events.len() == 1 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                assert!(
                    !cal_c.inner.borrow().state.local_events.is_empty(),
                    "local_events empty: loaded={}, logs={:?}",
                    cal_c.calendar_snapshot().local_loaded,
                    logs_diag.borrow()
                );
                let id = cal_c.inner.borrow().state.local_events[0].id;
                cal_c.on_message(&FeatureIn::Calendar(CalendarIn::DeleteEvent { id }));
                for _ in 0..100 {
                    if cal_c.inner.borrow().state.local_events.is_empty() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                ml.quit();
            });
            main_loop.run();
        })
        .expect("MainContext");

        assert!(cal.calendar_snapshot().local_loaded);
        assert!(cal.inner.borrow().state.local_events.is_empty());
        assert!(sent.borrow().iter().any(|m| matches!(
            m,
            FeatureOut::Calendar(CalendarOut::TimerDone {
                mode: TimerMode::Focus,
                play_sound: true,
            })
        )));
        assert!(acts.borrow().iter().any(|a| {
            a.on && matches!(a.kind, ActivityKind::Short { ms: 3000 })
        }));
        assert!(logs.borrow().iter().all(|(lvl, msg)| {
            *lvl == LogLevel::Debug && !msg.contains("Sự kiện bí mật")
        }));

        drop(cal);
        let _ = fs::remove_dir_all(dir);
    }
}
