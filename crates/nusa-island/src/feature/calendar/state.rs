//! Lịch thuần (`CalendarDate`, `month_grid`, `week_strip`) và máy trạng thái bất biến `CalendarState`.
//!
//! Toàn bộ tính toán ngày tháng dùng `gtk::glib::DateTime`, tách khỏi GTK widget và D-Bus.

use std::collections::HashSet;

use gtk::glib;

use super::db::LocalEvent;
use super::protocol::{CalendarOut, MAX_EVENT_TITLE_CHARS, TimerAction, TimerMode};
use super::timer::{PomodoroTimer, TimerStep, completion_banner};
use crate::feature::{ActivityKind, ActivityUpdate};

pub const WEEKDAYS_SHORT: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const SECONDS_PER_DAY: i64 = 86_400;

/// Ngày dương lịch thuần `(năm, tháng 1..=12, ngày 1..=31)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl CalendarDate {
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Option<Self> {
        if !(1..=12).contains(&month) {
            return None;
        }
        let max_d = days_in_month(year, month);
        if day < 1 || day > max_d {
            return None;
        }
        Some(Self { year, month, day })
    }

    pub fn today_local() -> Self {
        glib::DateTime::now_local()
            .ok()
            .map(Self::from_glib)
            .unwrap_or(Self {
                year: 2026,
                month: 1,
                day: 1,
            })
    }

    fn from_glib(dt: glib::DateTime) -> Self {
        Self {
            year: dt.year(),
            month: dt.month().clamp(1, 12) as u8,
            day: dt.day_of_month().clamp(1, 31) as u8,
        }
    }

    fn to_glib_midnight(self) -> Option<glib::DateTime> {
        glib::DateTime::from_local(
            self.year,
            i32::from(self.month),
            i32::from(self.day),
            0,
            0,
            0.0,
        )
        .ok()
    }

    /// Mốc giây Unix lúc 00:00:00 giờ địa phương của ngày này.
    pub fn start_unix_local(self) -> Option<i64> {
        self.to_glib_midnight().map(|dt| dt.to_unix())
    }

    /// Mốc giây Unix lúc 00:00:00 giờ địa phương của ngày kế tiếp (biên trên nửa mở `[start, end)`).
    pub fn end_unix_local(self) -> Option<i64> {
        self.add_days(1).start_unix_local()
    }

    /// Thứ trong tuần đánh số `0 = T2 .. 6 = CN`.
    pub fn weekday_mon0(self) -> usize {
        self.to_glib_midnight()
            .map(|dt| (dt.day_of_week() - 1).clamp(0, 6) as usize)
            .unwrap_or(0)
    }

    /// Số thứ tự tuần ISO 8601 trong năm (`1..=53`).
    pub fn iso_week(self) -> i32 {
        self.to_glib_midnight()
            .map(|dt| dt.week_of_year())
            .unwrap_or(1)
    }

    pub fn add_days(self, delta: i32) -> Self {
        self.to_glib_midnight()
            .and_then(|dt| dt.add_days(delta).ok())
            .map(Self::from_glib)
            .unwrap_or(self)
    }
}

/// Số ngày của tháng `(year, month)` theo lịch Gregory.
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 30,
    }
}

/// Cộng `delta` tháng (âm hoặc dương) cho cặp `(year, month)`.
pub fn shift_year_month(year: i32, month: u8, delta: i32) -> (i32, u8) {
    let total = i64::from(year) * 12 + i64::from(month.saturating_sub(1)) + i64::from(delta);
    let next_year = total.div_euclid(12) as i32;
    let next_month = (total.rem_euclid(12) + 1) as u8;
    (next_year, next_month)
}

/// Lưới tuần của tháng `(year, month)` bắt đầu từ Thứ Hai (`0 = ô trống`).
pub fn month_grid(year: i32, month: u8) -> Vec<[u8; 7]> {
    let Some(first) = CalendarDate::from_ymd(year, month, 1) else {
        return Vec::new();
    };
    let offset = first.weekday_mon0();
    let total_days = days_in_month(year, month);
    let mut weeks = Vec::new();
    let mut row = [0u8; 7];
    let mut col = offset;
    for day in 1..=total_days {
        row[col] = day;
        col += 1;
        if col == 7 {
            weeks.push(row);
            row = [0u8; 7];
            col = 0;
        }
    }
    if col > 0 {
        weeks.push(row);
    }
    weeks
}

/// Dải 6 ngày quanh `today`: `[today - 2 ..= today + 3]` (khớp `home.py`: hôm nay ở vị trí thứ 3).
pub fn week_strip(today: CalendarDate) -> [CalendarDate; 6] {
    [
        today.add_days(-2),
        today.add_days(-1),
        today,
        today.add_days(1),
        today.add_days(2),
        today.add_days(3),
    ]
}

/// Khoảng giây Unix `[đầu tháng - 7 ngày, cuối tháng + 14 ngày]` gửi cho `SetTimeRange`.
pub fn eds_time_range(year: i32, month: u8) -> (i64, i64) {
    let first = CalendarDate::from_ymd(year, month, 1).unwrap_or_else(CalendarDate::today_local);
    let last = CalendarDate::from_ymd(year, month, days_in_month(year, month)).unwrap_or(first);
    let since = first
        .add_days(-7)
        .start_unix_local()
        .unwrap_or(0);
    let until = last
        .add_days(14)
        .end_unix_local()
        .unwrap_or(since + 52 * SECONDS_PER_DAY);
    (since, until)
}

/// Phân tích chuỗi giờ `"HH:MM"` (hoặc `"H:MM"`) dùng cho form thêm sự kiện cục bộ.
pub fn parse_hh_mm(raw: &str) -> Option<(u8, u8)> {
    let trimmed = raw.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    if m_str.len() != 2 || h_str.is_empty() || h_str.len() > 2 {
        return None;
    }
    let h: u8 = h_str.parse().ok()?;
    let m: u8 = m_str.parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}

/// Tạo `(start_ts, end_ts)` theo giờ địa phương cho ngày `date`.
pub fn build_local_event_timestamps(
    date: CalendarDate,
    hh_mm: &str,
    all_day: bool,
) -> Option<(i64, i64)> {
    if all_day {
        let start = date.start_unix_local()?;
        let end = date.end_unix_local()?;
        return Some((start, end.max(start)));
    }
    let (hour, min) = parse_hh_mm(hh_mm)?;
    let dt = glib::DateTime::from_local(
        date.year,
        i32::from(date.month),
        i32::from(date.day),
        i32::from(hour),
        i32::from(min),
        0.0,
    )
    .ok()?;
    let start = dt.to_unix();
    Some((start, start + 3600))
}

/// Sự kiện nhận từ `org.gnome.Shell.CalendarServer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdsEvent {
    pub uid: String,
    pub title: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub all_day: bool,
}

impl EdsEvent {
    pub fn belongs_to_client(&self, source_uid: &str) -> bool {
        if source_uid.is_empty() {
            return false;
        }
        self.uid == source_uid
            || self
                .uid
                .strip_prefix(source_uid)
                .is_some_and(|rest| rest.starts_with('\n') || rest.starts_with(':') || rest.starts_with('/'))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventSource {
    Local(i64),
    Eds(String),
}

/// Sự kiện thống nhất dùng cho giao diện `HomeSlot::Week` và `View::Calendar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventItem {
    pub source: EventSource,
    pub title: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub all_day: bool,
}

impl CalendarEventItem {
    pub fn local_id(&self) -> Option<i64> {
        match self.source {
            EventSource::Local(id) => Some(id),
            EventSource::Eds(_) => None,
        }
    }

    pub fn is_eds(&self) -> bool {
        matches!(self.source, EventSource::Eds(_))
    }

    pub fn overlaps_day(&self, day_start: i64, day_end: i64) -> bool {
        if self.end_ts <= self.start_ts {
            self.start_ts >= day_start && self.start_ts < day_end
        } else {
            self.start_ts < day_end && self.end_ts > day_start
        }
    }

    pub fn format_detail(&self) -> String {
        if self.all_day {
            return "Cả ngày".to_owned();
        }
        let Some(start_dt) = glib::DateTime::from_unix_local(self.start_ts).ok() else {
            return String::new();
        };
        if self.end_ts <= self.start_ts {
            return format!("{:02}:{:02}", start_dt.hour(), start_dt.minute());
        }
        let Some(end_dt) = glib::DateTime::from_unix_local(self.end_ts).ok() else {
            return format!("{:02}:{:02}", start_dt.hour(), start_dt.minute());
        };
        let same_day = start_dt.year() == end_dt.year()
            && start_dt.month() == end_dt.month()
            && start_dt.day_of_month() == end_dt.day_of_month();
        if same_day {
            format!(
                "{:02}:{:02} – {:02}:{:02}",
                start_dt.hour(),
                start_dt.minute(),
                end_dt.hour(),
                end_dt.minute()
            )
        } else {
            format!(
                "{:02}:{:02} {}/{} – {:02}:{:02} {}/{}",
                start_dt.hour(),
                start_dt.minute(),
                start_dt.day_of_month(),
                start_dt.month(),
                end_dt.hour(),
                end_dt.minute(),
                end_dt.day_of_month(),
                end_dt.month(),
            )
        }
    }
}

/// Trạng thái thuần của toàn bộ feature `calendar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarState {
    pub sync_eds: bool,
    pub today: CalendarDate,
    pub viewed_year: i32,
    pub viewed_month: u8,
    pub selected_date: CalendarDate,
    pub local_events: Vec<LocalEvent>,
    pub local_loaded: bool,
    pub eds_events: Vec<EdsEvent>,
    pub timer: PomodoroTimer,
    pub timer_banner: Option<String>,
}

impl Default for CalendarState {
    fn default() -> Self {
        Self::new(CalendarDate::today_local())
    }
}

impl CalendarState {
    pub fn new(today: CalendarDate) -> Self {
        Self {
            sync_eds: true,
            today,
            viewed_year: today.year,
            viewed_month: today.month,
            selected_date: today,
            local_events: Vec::new(),
            local_loaded: false,
            eds_events: Vec::new(),
            timer: PomodoroTimer::new(),
            timer_banner: None,
        }
    }

    pub fn current_eds_range(&self) -> (i64, i64) {
        eds_time_range(self.viewed_year, self.viewed_month)
    }

    /// Hợp nhất danh sách sự kiện cục bộ và sự kiện EDS (khi `sync_eds == true`).
    pub fn all_events(&self) -> Vec<CalendarEventItem> {
        let mut items = Vec::with_capacity(
            self.local_events.len() + if self.sync_eds { self.eds_events.len() } else { 0 },
        );
        for ev in &self.local_events {
            items.push(CalendarEventItem {
                source: EventSource::Local(ev.id),
                title: ev.title.clone(),
                start_ts: ev.start_ts,
                end_ts: ev.end_ts,
                all_day: ev.all_day,
            });
        }
        if self.sync_eds {
            for ev in &self.eds_events {
                items.push(CalendarEventItem {
                    source: EventSource::Eds(ev.uid.clone()),
                    title: ev.title.clone(),
                    start_ts: ev.start_ts,
                    end_ts: ev.end_ts,
                    all_day: ev.all_day,
                });
            }
        }
        items
    }

    /// Lọc và sắp xếp các sự kiện trùng với `date`.
    pub fn events_for_day(&self, date: CalendarDate) -> Vec<CalendarEventItem> {
        let (Some(day_start), Some(day_end)) = (date.start_unix_local(), date.end_unix_local())
        else {
            return Vec::new();
        };
        let mut items: Vec<CalendarEventItem> = self
            .all_events()
            .into_iter()
            .filter(|ev| ev.overlaps_day(day_start, day_end))
            .collect();
        items.sort_by(|a, b| {
            b.all_day
                .cmp(&a.all_day)
                .then_with(|| a.start_ts.cmp(&b.start_ts))
                .then_with(|| a.end_ts.cmp(&b.end_ts))
                .then_with(|| a.title.cmp(&b.title))
        });
        items
    }

    /// Tập các ngày `1..=days_in_month` có sự kiện trong tháng đang xem `(viewed_year, viewed_month)`.
    pub fn event_days_in_viewed_month(&self) -> HashSet<u8> {
        let items = self.all_events();
        if items.is_empty() {
            return HashSet::new();
        }
        let max_d = days_in_month(self.viewed_year, self.viewed_month);
        let mut days = HashSet::new();
        for d in 1..=max_d {
            if let Some(date) = CalendarDate::from_ymd(self.viewed_year, self.viewed_month, d)
                && let (Some(s), Some(e)) = (date.start_unix_local(), date.end_unix_local())
                && items.iter().any(|ev| ev.overlaps_day(s, e))
            {
                days.insert(d);
            }
        }
        days
    }

    /// Kiểm tra từng ngày trong dải 6 ngày quanh `today` có sự kiện hay không.
    pub fn week_strip_dots(&self) -> [bool; 6] {
        let strip = week_strip(self.today);
        let items = self.all_events();
        std::array::from_fn(|i| {
            let d = strip[i];
            if let (Some(s), Some(e)) = (d.start_unix_local(), d.end_unix_local()) {
                items.iter().any(|ev| ev.overlaps_day(s, e))
            } else {
                false
            }
        })
    }

    /// Chuyển trạng thái thuần `apply(self, event, now_ms, wall_ms) -> (Self, Vec<CalendarEffect>)`.
    pub fn apply(
        mut self,
        event: CalendarEvent,
        now_ms: i64,
        wall_ms: i64,
    ) -> (Self, Vec<CalendarEffect>) {
        let mut effects = Vec::new();
        match event {
            CalendarEvent::LocalLoaded(rows) | CalendarEvent::LocalDbSynced(rows) => {
                self.local_events = rows;
                self.local_loaded = true;
                effects.push(CalendarEffect::NotifyCalendarViews);
            }
            CalendarEvent::EdsEventsAddedOrUpdated(incoming) => {
                if !self.sync_eds || incoming.is_empty() {
                    return (self, effects);
                }
                for item in incoming {
                    if let Some(existing) = self.eds_events.iter_mut().find(|e| e.uid == item.uid) {
                        *existing = item;
                    } else {
                        self.eds_events.push(item);
                    }
                }
                effects.push(CalendarEffect::NotifyCalendarViews);
            }
            CalendarEvent::EdsEventsRemoved(uids) => {
                if uids.is_empty() {
                    return (self, effects);
                }
                let before = self.eds_events.len();
                self.eds_events.retain(|e| !uids.iter().any(|u| u == &e.uid));
                if self.eds_events.len() != before {
                    effects.push(CalendarEffect::NotifyCalendarViews);
                }
            }
            CalendarEvent::EdsClientDisappeared(source_uid) => {
                let before = self.eds_events.len();
                self.eds_events.retain(|e| !e.belongs_to_client(&source_uid));
                if self.eds_events.len() != before {
                    effects.push(CalendarEffect::NotifyCalendarViews);
                }
            }
            CalendarEvent::EdsCleared => {
                if !self.eds_events.is_empty() {
                    self.eds_events.clear();
                    effects.push(CalendarEffect::NotifyCalendarViews);
                }
            }
            CalendarEvent::SetConfig {
                sync_eds,
                focus_min,
                break_min,
                sound,
            } => {
                let step = self.timer.apply_config(focus_min, break_min, sound);
                self.push_timer_step_effects(step, now_ms, &mut effects);

                if self.sync_eds != sync_eds {
                    self.sync_eds = sync_eds;
                    if sync_eds {
                        let (since, until) = self.current_eds_range();
                        effects.push(CalendarEffect::EdsSetTimeRange {
                            since,
                            until,
                            force_reload: true,
                        });
                    } else if !self.eds_events.is_empty() {
                        self.eds_events.clear();
                        effects.push(CalendarEffect::NotifyCalendarViews);
                    }
                }
            }
            CalendarEvent::TimerCmd(action) => {
                let step = self.timer.apply_cmd(action, now_ms);
                self.push_timer_step_effects(step, now_ms, &mut effects);
            }
            CalendarEvent::TimerSetMode(mode) => {
                let step = self.timer.set_mode(mode);
                self.push_timer_step_effects(step, now_ms, &mut effects);
            }
            CalendarEvent::TimerSetMinutes(minutes) => {
                let step = self.timer.set_minutes(minutes);
                self.push_timer_step_effects(step, now_ms, &mut effects);
            }
            CalendarEvent::TimerToggleSound => {
                self.timer.toggle_sound();
                effects.push(CalendarEffect::NotifyTimerViews);
            }
            CalendarEvent::TimerComplete => {
                let step = self.timer.complete(now_ms);
                self.push_timer_step_effects(step, now_ms, &mut effects);
            }
            CalendarEvent::AddEvent {
                title,
                start_ts,
                end_ts,
                all_day,
            } => {
                let trimmed = title.trim();
                if !trimmed.is_empty()
                    && trimmed.chars().count() <= MAX_EVENT_TITLE_CHARS
                    && end_ts >= start_ts
                {
                    effects.push(CalendarEffect::DbInsert {
                        title: trimmed.to_owned(),
                        start_ts,
                        end_ts,
                        all_day,
                        created_at_ms: wall_ms,
                    });
                }
            }
            CalendarEvent::DeleteLocalEvent(id) => {
                if id > 0 {
                    effects.push(CalendarEffect::DbDelete(id));
                }
            }
            CalendarEvent::SelectDate(date) => {
                let month_changed =
                    date.year != self.viewed_year || date.month != self.viewed_month;
                if self.selected_date != date || month_changed {
                    self.selected_date = date;
                    self.viewed_year = date.year;
                    self.viewed_month = date.month;
                    effects.push(CalendarEffect::NotifyCalendarViews);
                    if month_changed && self.sync_eds {
                        let (since, until) = self.current_eds_range();
                        effects.push(CalendarEffect::EdsSetTimeRange {
                            since,
                            until,
                            force_reload: false,
                        });
                    }
                }
            }
            CalendarEvent::NavigateMonth(delta) => {
                if delta == 0 {
                    return (self, effects);
                }
                let (next_year, next_month) =
                    shift_year_month(self.viewed_year, self.viewed_month, delta);
                self.viewed_year = next_year;
                self.viewed_month = next_month;
                self.selected_date =
                    if next_year == self.today.year && next_month == self.today.month {
                        self.today
                    } else {
                        CalendarDate::from_ymd(next_year, next_month, 1).unwrap_or(self.today)
                    };
                effects.push(CalendarEffect::NotifyCalendarViews);
                if self.sync_eds {
                    let (since, until) = self.current_eds_range();
                    effects.push(CalendarEffect::EdsSetTimeRange {
                        since,
                        until,
                        force_reload: false,
                    });
                }
            }
            CalendarEvent::RefreshToday(new_today) => {
                if new_today != self.today {
                    let old_today = self.today;
                    self.today = new_today;
                    if self.selected_date == old_today {
                        self.selected_date = new_today;
                    }
                    let was_viewing_old_month =
                        self.viewed_year == old_today.year && self.viewed_month == old_today.month;
                    let month_changed = was_viewing_old_month
                        && (new_today.year != old_today.year || new_today.month != old_today.month);
                    if month_changed {
                        self.viewed_year = new_today.year;
                        self.viewed_month = new_today.month;
                    }
                    effects.push(CalendarEffect::NotifyCalendarViews);
                    if month_changed && self.sync_eds {
                        let (since, until) = self.current_eds_range();
                        effects.push(CalendarEffect::EdsSetTimeRange {
                            since,
                            until,
                            force_reload: false,
                        });
                    }
                }
            }
        }
        (self, effects)
    }

    fn push_timer_step_effects(
        &mut self,
        step: TimerStep,
        now_ms: i64,
        effects: &mut Vec<CalendarEffect>,
    ) {
        if step.cancel_finish {
            effects.push(CalendarEffect::CancelFinishTimer);
        }
        if let Some(delay_ms) = step.schedule_finish_ms {
            effects.push(CalendarEffect::ScheduleFinishTimer { delay_ms });
        }
        if let Some((finished_mode, play_sound)) = step.completed {
            self.timer_banner = Some(completion_banner(finished_mode).to_owned());
            effects.push(CalendarEffect::SendOut(CalendarOut::TimerDone {
                mode: finished_mode,
                play_sound,
            }));
            effects.push(CalendarEffect::Activity(ActivityUpdate {
                on: true,
                kind: ActivityKind::Short { ms: 3000 },
            }));
        }
        if step.emit_state {
            effects.push(CalendarEffect::SendOut(self.timer.to_wire(now_ms)));
            effects.push(CalendarEffect::SyncUiTimer);
            effects.push(CalendarEffect::NotifyTimerViews);
        }
    }
}

/// Sự kiện đầu vào của [`CalendarState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarEvent {
    LocalLoaded(Vec<LocalEvent>),
    LocalDbSynced(Vec<LocalEvent>),
    EdsEventsAddedOrUpdated(Vec<EdsEvent>),
    EdsEventsRemoved(Vec<String>),
    EdsClientDisappeared(String),
    EdsCleared,
    SetConfig {
        sync_eds: bool,
        focus_min: u16,
        break_min: u16,
        sound: bool,
    },
    TimerCmd(TimerAction),
    TimerSetMode(TimerMode),
    TimerSetMinutes(u16),
    TimerToggleSound,
    TimerComplete,
    AddEvent {
        title: String,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
    },
    DeleteLocalEvent(i64),
    SelectDate(CalendarDate),
    NavigateMonth(i32),
    RefreshToday(CalendarDate),
}

/// Hiệu ứng phụ phát ra từ [`CalendarState::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarEffect {
    DbInsert {
        title: String,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
        created_at_ms: i64,
    },
    DbDelete(i64),
    EdsSetTimeRange {
        since: i64,
        until: i64,
        force_reload: bool,
    },
    SendOut(CalendarOut),
    ScheduleFinishTimer {
        delay_ms: u64,
    },
    CancelFinishTimer,
    Activity(ActivityUpdate),
    SyncUiTimer,
    NotifyTimerViews,
    NotifyCalendarViews,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::calendar::protocol::TimerPhase;

    #[test]
    fn calendar_date_month_grid_and_week_strip_are_accurate() {
        // Tháng 12/2026: ngày 1/12/2026 là Thứ Ba (cột 1).
        let dec1 = CalendarDate::from_ymd(2026, 12, 1).unwrap();
        assert_eq!(dec1.weekday_mon0(), 1);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2024, 2), 29); // năm nhuận
        assert_eq!(days_in_month(2025, 2), 28);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert!(CalendarDate::from_ymd(2026, 2, 29).is_none());
        assert!(CalendarDate::from_ymd(2026, 13, 1).is_none());

        let grid = month_grid(2026, 12);
        assert_eq!(grid[0], [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(grid[4], [28, 29, 30, 31, 0, 0, 0]);

        // Dải tuần 6 ngày quanh Chủ Nhật 2026-12-06: [4, 5, 6, 7, 8, 9].
        let dec6 = CalendarDate::from_ymd(2026, 12, 6).unwrap();
        assert_eq!(dec6.weekday_mon0(), 6);
        assert_eq!(dec6.iso_week(), 49);
        let strip = week_strip(dec6);
        assert_eq!(strip.map(|d| d.day), [4, 5, 6, 7, 8, 9]);
        assert_eq!(strip[2], dec6);

        assert_eq!(shift_year_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_year_month(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn parse_hh_mm_and_build_timestamps_handle_valid_and_invalid() {
        assert_eq!(parse_hh_mm("09:30"), Some((9, 30)));
        assert_eq!(parse_hh_mm("9:05"), Some((9, 5)));
        assert_eq!(parse_hh_mm("23:59"), Some((23, 59)));
        assert_eq!(parse_hh_mm("24:00"), None);
        assert_eq!(parse_hh_mm("12:60"), None);
        assert_eq!(parse_hh_mm("12:5"), None);
        assert_eq!(parse_hh_mm("abc"), None);

        let d = CalendarDate::from_ymd(2026, 12, 6).unwrap();
        let (s, e) = build_local_event_timestamps(d, "14:15", false).unwrap();
        assert_eq!(e - s, 3600);
        let (ds, de) = build_local_event_timestamps(d, "", true).unwrap();
        assert!(de > ds);
    }

    #[test]
    fn merges_local_and_eds_events_filters_days_and_respects_sync_eds() {
        let today = CalendarDate::from_ymd(2026, 12, 6).unwrap();
        let dec7 = CalendarDate::from_ymd(2026, 12, 7).unwrap();
        let s6 = today.start_unix_local().unwrap();
        let s7 = dec7.start_unix_local().unwrap();
        let e7 = dec7.end_unix_local().unwrap();

        let state = CalendarState::new(today);
        let (state, _) = state.apply(
            CalendarEvent::LocalLoaded(vec![LocalEvent {
                id: 1,
                title: "Họp cục bộ".into(),
                start_ts: s6 + 3600,
                end_ts: s6 + 7200,
                all_day: false,
                created_at_ms: 1,
            }]),
            0,
            100,
        );
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![
                EdsEvent {
                    uid: "src1\nevt1".into(),
                    title: "Cả ngày EDS".into(),
                    start_ts: s6,
                    end_ts: s7, // midnight hôm sau (exclusive) -> chỉ thuộc ngày 6, không tràn sang ngày 7!
                    all_day: true,
                },
                EdsEvent {
                    uid: "src2\nevt2".into(),
                    title: "Ngày 7".into(),
                    start_ts: s7 + 9 * 3600,
                    end_ts: s7 + 10 * 3600,
                    all_day: false,
                },
            ]),
            0,
            100,
        );

        let day6 = state.events_for_day(today);
        assert_eq!(day6.len(), 2);
        // Sự kiện cả ngày đứng trước sự kiện có giờ.
        assert_eq!(day6[0].title, "Cả ngày EDS");
        assert_eq!(day6[0].format_detail(), "Cả ngày");
        assert_eq!(day6[1].title, "Họp cục bộ");
        assert_eq!(day6[1].local_id(), Some(1));

        let day7 = state.events_for_day(dec7);
        assert_eq!(day7.len(), 1);
        assert_eq!(day7[0].title, "Ngày 7");
        assert!(day7[0].is_eds());
        assert_eq!(day7[0].local_id(), None);
        assert!(e7 > s7);

        let month_dots = state.event_days_in_viewed_month();
        assert!(month_dots.contains(&6) && month_dots.contains(&7));

        let strip_dots = state.week_strip_dots();
        // today ở index 2, today+1 (ngày 7) ở index 3.
        assert_eq!(strip_dots, [false, false, true, true, false, false]);

        // Cập nhật cùng uid EDS -> thay thế chứ không nhân đôi.
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![EdsEvent {
                uid: "src1\nevt1".into(),
                title: "Cả ngày EDS (sửa)".into(),
                start_ts: s6,
                end_ts: s7,
                all_day: true,
            }]),
            0,
            100,
        );
        assert_eq!(state.events_for_day(today)[0].title, "Cả ngày EDS (sửa)");

        // ClientDisappeared xoá đúng source src1.
        let (state, _) = state.apply(CalendarEvent::EdsClientDisappeared("src1".into()), 0, 100);
        assert_eq!(state.events_for_day(today).len(), 1);
        assert_eq!(state.events_for_day(dec7).len(), 1);

        // EventsRemoved xoá đúng uid src2\nevt2.
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsRemoved(vec!["src2\nevt2".into()]),
            0,
            100,
        );
        assert!(state.events_for_day(dec7).is_empty());

        // Tắt sync_eds xoá eds_events và không nhận thêm.
        let (state, fx) = state.apply(
            CalendarEvent::SetConfig {
                sync_eds: false,
                focus_min: 25,
                break_min: 5,
                sound: true,
            },
            0,
            100,
        );
        assert!(fx.is_empty()); // eds_events đã rỗng từ trước
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![EdsEvent {
                uid: "ignored".into(),
                title: "Bị bỏ qua".into(),
                start_ts: s6,
                end_ts: s6 + 3600,
                all_day: false,
            }]),
            0,
            100,
        );
        assert!(state.eds_events.is_empty());
    }

    #[test]
    fn navigation_selection_add_delete_and_timer_effects() {
        let today = CalendarDate::from_ymd(2026, 12, 6).unwrap();
        let state = CalendarState::new(today);

        // Điều hướng sang tháng 1/2027 -> phát EdsSetTimeRange & đặt selected_date = 2027-01-01.
        let (state, fx) = state.apply(CalendarEvent::NavigateMonth(1), 0, 100);
        assert_eq!(state.viewed_year, 2027);
        assert_eq!(state.viewed_month, 1);
        assert_eq!(state.selected_date, CalendarDate::from_ymd(2027, 1, 1).unwrap());
        assert!(fx.iter().any(|e| matches!(e, CalendarEffect::EdsSetTimeRange { .. })));

        // Quay lại tháng 12/2026 -> selected_date quay lại today.
        let (state, _) = state.apply(CalendarEvent::NavigateMonth(-1), 0, 100);
        assert_eq!(state.selected_date, today);

        // Timer start -> pause -> complete phát đủ hiệu ứng.
        let (state, fx) = state.apply(CalendarEvent::TimerCmd(TimerAction::Start), 1000, 100);
        assert_eq!(state.timer.phase, TimerPhase::Running);
        assert!(fx.iter().any(|e| matches!(
            e,
            CalendarEffect::ScheduleFinishTimer {
                delay_ms: 1_500_000
            }
        )));
        assert!(fx.iter().any(|e| matches!(
            e,
            CalendarEffect::SendOut(CalendarOut::TimerState {
                phase: TimerPhase::Running,
                ..
            })
        )));

        let (state, fx) = state.apply(CalendarEvent::TimerComplete, 1_501_000, 100);
        assert_eq!(state.timer.phase, TimerPhase::Idle);
        assert_eq!(state.timer_banner.as_deref(), Some("Hết giờ Tập trung!"));
        assert!(fx.iter().any(|e| matches!(
            e,
            CalendarEffect::SendOut(CalendarOut::TimerDone {
                mode: TimerMode::Focus,
                play_sound: true,
            })
        )));
        assert!(fx.iter().any(|e| matches!(
            e,
            CalendarEffect::Activity(ActivityUpdate {
                on: true,
                kind: ActivityKind::Short { ms: 3000 },
            })
        )));

        // AddEvent & DeleteLocalEvent
        let (state, fx) = state.apply(
            CalendarEvent::AddEvent {
                title: "  Đi chợ  ".into(),
                start_ts: 1000,
                end_ts: 2000,
                all_day: false,
            },
            10,
            999,
        );
        assert_eq!(
            fx,
            vec![CalendarEffect::DbInsert {
                title: "Đi chợ".into(),
                start_ts: 1000,
                end_ts: 2000,
                all_day: false,
                created_at_ms: 999,
            }]
        );
        let (_state, fx) = state.apply(CalendarEvent::DeleteLocalEvent(7), 10, 999);
        assert_eq!(fx, vec![CalendarEffect::DbDelete(7)]);
    }

    #[test]
    fn formatting_config_timer_and_today_rollover_work() {
        let d1 = CalendarDate::from_ymd(2026, 12, 31).unwrap();
        let d2 = CalendarDate::from_ymd(2027, 1, 1).unwrap();
        let s1 = d1.start_unix_local().unwrap();
        let s2 = d2.start_unix_local().unwrap();

        let all_day = CalendarEventItem {
            source: EventSource::Eds("src1\nu1".into()),
            title: "Tết Dương lịch".into(),
            start_ts: s1,
            end_ts: s2,
            all_day: true,
        };
        assert!(all_day.is_eds());
        assert_eq!(all_day.local_id(), None);
        assert_eq!(all_day.format_detail(), "Cả ngày");

        let single_point = CalendarEventItem {
            source: EventSource::Local(1),
            title: "Mốc".into(),
            start_ts: s1 + 9 * 3600 + 5 * 60,
            end_ts: s1 + 9 * 3600 + 5 * 60,
            all_day: false,
        };
        assert!(!single_point.is_eds());
        assert_eq!(single_point.local_id(), Some(1));
        assert_eq!(single_point.format_detail(), "09:05");

        let same_day = CalendarEventItem {
            end_ts: s1 + 10 * 3600 + 30 * 60,
            ..single_point.clone()
        };
        assert_eq!(same_day.format_detail(), "09:05 – 10:30");

        let multi_day = CalendarEventItem {
            end_ts: s2 + 8 * 3600,
            ..single_point
        };
        assert_eq!(multi_day.format_detail(), "09:05 31/12 – 08:00 1/1");

        // Config + TimerMode/Minutes/Sound + RefreshToday sang tháng mới + SelectDate + NavigateMonth(0).
        let state = CalendarState::new(d1);
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![EdsEvent {
                uid: "src0\ne0".into(),
                title: "Pre".into(),
                start_ts: s1,
                end_ts: s1 + 60,
                all_day: false,
            }]),
            100,
            100,
        );
        let (state, fx) = state.apply(
            CalendarEvent::SetConfig {
                sync_eds: false,
                focus_min: 30,
                break_min: 7,
                sound: false,
            },
            100,
            100,
        );
        assert!(!state.sync_eds);
        assert!(state.eds_events.is_empty());
        assert_eq!(state.timer.focus_min, 30);
        assert!(fx.contains(&CalendarEffect::NotifyCalendarViews));
        assert!(fx.contains(&CalendarEffect::NotifyTimerViews));

        let (state, _) = state.apply(CalendarEvent::TimerSetMode(TimerMode::Break), 100, 100);
        assert_eq!(state.timer.mode, TimerMode::Break);
        let (state, _) = state.apply(CalendarEvent::TimerSetMinutes(10), 100, 100);
        assert_eq!(state.timer.break_min, 10);
        let (state, _) = state.apply(CalendarEvent::TimerToggleSound, 100, 100);
        assert!(state.timer.sound);

        // Bật lại sync_eds -> thêm & cập nhật & xoá EDS events.
        let (state, fx) = state.apply(
            CalendarEvent::SetConfig {
                sync_eds: true,
                focus_min: 30,
                break_min: 10,
                sound: true,
            },
            100,
            100,
        );
        assert!(fx.iter().any(|e| matches!(
            e,
            CalendarEffect::EdsSetTimeRange {
                force_reload: true,
                ..
            }
        )));
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![
                EdsEvent {
                    uid: "srcA\ne1".into(),
                    title: "A1".into(),
                    start_ts: s1,
                    end_ts: s1 + 60,
                    all_day: false,
                },
                EdsEvent {
                    uid: "srcB\ne2".into(),
                    title: "B2".into(),
                    start_ts: s1,
                    end_ts: s1 + 60,
                    all_day: false,
                },
            ]),
            100,
            100,
        );
        // Cập nhật đè UID cũ
        let (state, _) = state.apply(
            CalendarEvent::EdsEventsAddedOrUpdated(vec![EdsEvent {
                uid: "srcA\ne1".into(),
                title: "A1 updated".into(),
                start_ts: s1,
                end_ts: s1 + 120,
                all_day: false,
            }]),
            100,
            100,
        );
        assert_eq!(state.eds_events.len(), 2);
        let (state, _) = state.apply(CalendarEvent::EdsEventsRemoved(vec!["srcB\ne2".into()]), 100, 100);
        assert_eq!(state.eds_events.len(), 1);
        let (state, _) = state.apply(CalendarEvent::EdsClientDisappeared("srcA".into()), 100, 100);
        assert!(state.eds_events.is_empty());

        // NavigateMonth(0) no-op & RefreshToday qua tháng mới & SelectDate.
        let (state, fx) = state.apply(CalendarEvent::NavigateMonth(0), 100, 100);
        assert!(fx.is_empty());
        let (state, fx) = state.apply(CalendarEvent::RefreshToday(d2), 100, 100);
        assert_eq!(state.viewed_year, 2027);
        assert_eq!(state.viewed_month, 1);
        assert_eq!(state.selected_date, d2);
        assert!(fx.iter().any(|e| matches!(e, CalendarEffect::EdsSetTimeRange { .. })));

        let (state, fx) = state.apply(CalendarEvent::SelectDate(d2), 100, 100);
        assert!(fx.is_empty());
        let (state, fx) = state.apply(CalendarEvent::SelectDate(d1), 100, 100);
        assert_eq!(state.viewed_year, 2026);
        assert_eq!(state.viewed_month, 12);
        assert!(fx.iter().any(|e| matches!(e, CalendarEffect::EdsSetTimeRange { .. })));
    }
}
