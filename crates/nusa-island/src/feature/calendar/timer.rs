//! Máy đếm Pomodoro thuần (`Idle` / `Running` / `Paused`, chế độ `Focus` / `Break`).
//!
//! Không dùng timer hay đồng hồ hệ thống nội bộ: mọi hàm nhận `now_ms: i64` (monotonic ms)
//! từ tầng điều phối để kiểm thử đơn vị 100% tất định.

use super::protocol::{
    CalendarOut, DEFAULT_BREAK_MIN, DEFAULT_FOCUS_MIN, MAX_BREAK_MIN, MAX_FOCUS_MIN,
    MIN_BREAK_MIN, MIN_FOCUS_MIN, TimerAction, TimerMode, TimerPhase,
};

const MS_PER_MIN: u64 = 60_000;

/// Kết quả thuần sau mỗi thao tác lên [`PomodoroTimer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimerStep {
    pub emit_state: bool,
    pub completed: Option<(TimerMode, bool)>,
    pub schedule_finish_ms: Option<u64>,
    pub cancel_finish: bool,
}

/// Máy trạng thái thuần của đồng hồ Pomodoro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PomodoroTimer {
    pub phase: TimerPhase,
    pub mode: TimerMode,
    pub focus_min: u16,
    pub break_min: u16,
    pub sound: bool,
    pub total_ms: u64,
    pub remaining_ms: u64,
    pub started_at_ms: Option<i64>,
    pub anchor_remaining_ms: u64,
}

impl Default for PomodoroTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl PomodoroTimer {
    pub const fn new() -> Self {
        let total_ms = (DEFAULT_FOCUS_MIN as u64) * MS_PER_MIN;
        Self {
            phase: TimerPhase::Idle,
            mode: TimerMode::Focus,
            focus_min: DEFAULT_FOCUS_MIN,
            break_min: DEFAULT_BREAK_MIN,
            sound: true,
            total_ms,
            remaining_ms: total_ms,
            started_at_ms: None,
            anchor_remaining_ms: total_ms,
        }
    }

    pub const fn minute_bounds(mode: TimerMode) -> (u16, u16) {
        match mode {
            TimerMode::Focus => (MIN_FOCUS_MIN, MAX_FOCUS_MIN),
            TimerMode::Break => (MIN_BREAK_MIN, MAX_BREAK_MIN),
        }
    }

    pub const fn configured_minutes(&self) -> u16 {
        match self.mode {
            TimerMode::Focus => self.focus_min,
            TimerMode::Break => self.break_min,
        }
    }

    pub const fn duration_ms(&self) -> u64 {
        (self.configured_minutes() as u64) * MS_PER_MIN
    }

    /// Số mili-giây còn lại tại mốc monotonic `now_ms`.
    pub fn remaining_at(&self, now_ms: i64) -> u64 {
        match self.phase {
            TimerPhase::Running => {
                let elapsed = self
                    .started_at_ms
                    .map_or(0, |s| now_ms.saturating_sub(s).max(0) as u64);
                self.anchor_remaining_ms.saturating_sub(elapsed)
            }
            TimerPhase::Idle | TimerPhase::Paused => self.remaining_ms,
        }
    }

    /// Đóng gói tin `calendar.timer_state` tại thời điểm `now_ms`.
    pub fn to_wire(self, now_ms: i64) -> CalendarOut {
        CalendarOut::TimerState {
            phase: self.phase,
            mode: self.mode,
            total_ms: self.total_ms,
            remaining_ms: self.remaining_at(now_ms),
            at_ms: now_ms,
        }
    }

    /// Áp cấu hình từ `calendar.config`. Nếu đang `Idle`, cập nhật luôn mốc phút hiện tại.
    pub fn apply_config(
        &mut self,
        focus_min: u16,
        break_min: u16,
        sound: bool,
    ) -> TimerStep {
        let next_focus = focus_min.clamp(MIN_FOCUS_MIN, MAX_FOCUS_MIN);
        let next_break = break_min.clamp(MIN_BREAK_MIN, MAX_BREAK_MIN);
        let prev_total = self.total_ms;
        let prev_rem = self.remaining_ms;
        self.focus_min = next_focus;
        self.break_min = next_break;
        self.sound = sound;

        if self.phase == TimerPhase::Idle {
            let next_dur = self.duration_ms();
            self.total_ms = next_dur;
            self.remaining_ms = next_dur;
            self.anchor_remaining_ms = next_dur;
            if next_dur != prev_total || next_dur != prev_rem {
                return TimerStep {
                    emit_state: true,
                    ..TimerStep::default()
                };
            }
        }
        TimerStep::default()
    }

    /// Bật/tắt âm báo chuông từ UI `HomeSlot::Timer`.
    pub fn toggle_sound(&mut self) -> bool {
        self.sound = !self.sound;
        self.sound
    }

    /// Đổi chế độ Tập trung / Nghỉ. Nếu khác chế độ cũ sẽ đưa đồng hồ về `Idle` theo mốc mới.
    pub fn set_mode(&mut self, mode: TimerMode) -> TimerStep {
        if self.mode == mode {
            return TimerStep::default();
        }
        let was_running = self.phase == TimerPhase::Running;
        self.mode = mode;
        self.phase = TimerPhase::Idle;
        let dur = self.duration_ms();
        self.total_ms = dur;
        self.remaining_ms = dur;
        self.anchor_remaining_ms = dur;
        self.started_at_ms = None;
        TimerStep {
            emit_state: true,
            completed: None,
            schedule_finish_ms: None,
            cancel_finish: was_running,
        }
    }

    /// Chọn mốc phút trực tiếp trên thước (chỉ có hiệu lực khi `Idle`).
    pub fn set_minutes(&mut self, minutes: u16) -> TimerStep {
        if self.phase != TimerPhase::Idle {
            return TimerStep::default();
        }
        let (min_b, max_b) = Self::minute_bounds(self.mode);
        let clamped = minutes.clamp(min_b, max_b);
        let changed = match self.mode {
            TimerMode::Focus => {
                let prev = self.focus_min;
                self.focus_min = clamped;
                prev != clamped
            }
            TimerMode::Break => {
                let prev = self.break_min;
                self.break_min = clamped;
                prev != clamped
            }
        };
        if !changed {
            return TimerStep::default();
        }
        let dur = self.duration_ms();
        self.total_ms = dur;
        self.remaining_ms = dur;
        self.anchor_remaining_ms = dur;
        TimerStep {
            emit_state: true,
            ..TimerStep::default()
        }
    }

    /// Thực thi lệnh `start | pause | resume | reset`.
    pub fn apply_cmd(&mut self, action: TimerAction, now_ms: i64) -> TimerStep {
        match action {
            TimerAction::Start => {
                if self.phase != TimerPhase::Idle {
                    return TimerStep::default();
                }
                let dur = self.duration_ms();
                self.phase = TimerPhase::Running;
                self.total_ms = dur;
                self.remaining_ms = dur;
                self.anchor_remaining_ms = dur;
                self.started_at_ms = Some(now_ms);
                TimerStep {
                    emit_state: true,
                    completed: None,
                    schedule_finish_ms: Some(dur),
                    cancel_finish: true,
                }
            }
            TimerAction::Pause => {
                if self.phase != TimerPhase::Running {
                    return TimerStep::default();
                }
                let rem = self.remaining_at(now_ms);
                if rem == 0 {
                    return self.complete(now_ms);
                }
                self.phase = TimerPhase::Paused;
                self.remaining_ms = rem;
                self.anchor_remaining_ms = rem;
                self.started_at_ms = None;
                TimerStep {
                    emit_state: true,
                    completed: None,
                    schedule_finish_ms: None,
                    cancel_finish: true,
                }
            }
            TimerAction::Resume => {
                if self.phase != TimerPhase::Paused {
                    return TimerStep::default();
                }
                let rem = self.remaining_ms;
                if rem == 0 {
                    return self.complete(now_ms);
                }
                self.phase = TimerPhase::Running;
                self.anchor_remaining_ms = rem;
                self.started_at_ms = Some(now_ms);
                TimerStep {
                    emit_state: true,
                    completed: None,
                    schedule_finish_ms: Some(rem),
                    cancel_finish: true,
                }
            }
            TimerAction::Reset => {
                let dur = self.duration_ms();
                let was_running = self.phase == TimerPhase::Running;
                let changed =
                    self.phase != TimerPhase::Idle || self.total_ms != dur || self.remaining_ms != dur;
                self.phase = TimerPhase::Idle;
                self.total_ms = dur;
                self.remaining_ms = dur;
                self.anchor_remaining_ms = dur;
                self.started_at_ms = None;
                TimerStep {
                    emit_state: changed,
                    completed: None,
                    schedule_finish_ms: None,
                    cancel_finish: was_running,
                }
            }
        }
    }

    /// Hoàn tất bộ đếm khi hết giờ: trả pha về `Idle` với thời lượng gốc của chế độ vừa chạy.
    pub fn complete(&mut self, _now_ms: i64) -> TimerStep {
        if self.phase != TimerPhase::Running {
            return TimerStep::default();
        }
        let finished_mode = self.mode;
        let play_sound = self.sound;
        let dur = self.duration_ms();
        self.phase = TimerPhase::Idle;
        self.total_ms = dur;
        self.remaining_ms = dur;
        self.anchor_remaining_ms = dur;
        self.started_at_ms = None;
        TimerStep {
            emit_state: true,
            completed: Some((finished_mode, play_sound)),
            schedule_finish_ms: None,
            cancel_finish: true,
        }
    }
}

/// Định dạng thời gian đếm ngược `mm:ss` (làm tròn lên theo giây để tránh nhảy hụt ngay khi mới bấm).
pub fn format_mm_ss(ms: u64) -> String {
    let total_secs = ms.saturating_add(999) / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Thông điệp ngắn hiện trên notch thu gọn khi hết giờ.
pub const fn completion_banner(mode: TimerMode) -> &'static str {
    match mode {
        TimerMode::Focus => "Hết giờ Tập trung!",
        TimerMode::Break => "Hết giờ Nghỉ!",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_starts_idle_at_25_minutes_focus() {
        let t = PomodoroTimer::new();
        assert_eq!(t.phase, TimerPhase::Idle);
        assert_eq!(t.mode, TimerMode::Focus);
        assert_eq!(t.focus_min, 25);
        assert_eq!(t.break_min, 5);
        assert!(t.sound);
        assert_eq!(t.total_ms, 25 * MS_PER_MIN);
        assert_eq!(t.remaining_at(1000), 25 * MS_PER_MIN);
        assert_eq!(format_mm_ss(t.remaining_ms), "25:00");
    }

    #[test]
    fn start_pause_resume_reset_and_complete_transitions() {
        let mut t = PomodoroTimer::new();

        // Start tại t=10_000 -> Running, hẹn finish sau 1_500_000 ms.
        let step = t.apply_cmd(TimerAction::Start, 10_000);
        assert!(step.emit_state);
        assert_eq!(step.schedule_finish_ms, Some(1_500_000));
        assert_eq!(t.phase, TimerPhase::Running);

        // Start lần 2 khi đang Running là no-op.
        assert_eq!(t.apply_cmd(TimerAction::Start, 12_000), TimerStep::default());

        // Sau 5.5 giây -> còn 1_494_500 ms.
        assert_eq!(t.remaining_at(15_500), 1_494_500);

        // Pause tại t=20_000 -> còn 1_490_000 ms, huỷ finish timer.
        let step = t.apply_cmd(TimerAction::Pause, 20_000);
        assert!(step.emit_state && step.cancel_finish);
        assert_eq!(t.phase, TimerPhase::Paused);
        assert_eq!(t.remaining_ms, 1_490_000);
        assert_eq!(t.remaining_at(99_000), 1_490_000);

        // Resume tại t=100_000 -> Running lại với remaining_ms cũ.
        let step = t.apply_cmd(TimerAction::Resume, 100_000);
        assert!(step.emit_state);
        assert_eq!(step.schedule_finish_ms, Some(1_490_000));
        assert_eq!(t.remaining_at(110_000), 1_480_000);

        // Complete tại hết giờ -> về Idle, phát completed(Focus, true).
        let step = t.complete(1_590_000);
        assert!(step.emit_state && step.cancel_finish);
        assert_eq!(step.completed, Some((TimerMode::Focus, true)));
        assert_eq!(t.phase, TimerPhase::Idle);
        assert_eq!(t.remaining_ms, 1_500_000);

        // Reset khi đang chạy trả về Idle; reset khi đã Idle nguyên trạng không phát lại.
        t.apply_cmd(TimerAction::Start, 2_000_000);
        let step = t.apply_cmd(TimerAction::Reset, 2_005_000);
        assert!(step.emit_state && step.cancel_finish);
        assert_eq!(t.phase, TimerPhase::Idle);
        assert_eq!(t.apply_cmd(TimerAction::Reset, 2_006_000), TimerStep::default());
    }

    #[test]
    fn mode_minutes_config_and_pause_at_zero_behave_safely() {
        let mut t = PomodoroTimer::new();

        // Đổi phút khi Idle -> cập nhật và phát TimerState.
        let step = t.set_minutes(45);
        assert!(step.emit_state);
        assert_eq!(t.focus_min, 45);
        assert_eq!(t.total_ms, 45 * MS_PER_MIN);

        // Kẹp biên ngoài 5..=60.
        t.set_minutes(999);
        assert_eq!(t.focus_min, 60);
        t.set_minutes(1);
        assert_eq!(t.focus_min, 5);

        // Đổi sang Nghỉ, đặt 10 phút, tắt âm thanh.
        let step = t.set_mode(TimerMode::Break);
        assert!(step.emit_state);
        assert_eq!(t.mode, TimerMode::Break);
        assert_eq!(t.total_ms, 5 * MS_PER_MIN);
        assert!(!t.toggle_sound());

        t.set_minutes(10);
        assert_eq!(t.break_min, 10);
        assert_eq!(t.total_ms, 10 * MS_PER_MIN);

        // Khi đang Running: set_minutes bị bỏ qua, apply_config lưu ngầm không phá phiên chạy.
        t.apply_cmd(TimerAction::Start, 0);
        assert_eq!(t.set_minutes(20), TimerStep::default());
        assert_eq!(t.apply_config(30, 15, true), TimerStep::default());
        assert_eq!(t.total_ms, 10 * MS_PER_MIN);
        assert_eq!(t.break_min, 15);
        assert!(t.sound);

        // Pause sau khi đã quá hạn -> complete ngay.
        let step = t.apply_cmd(TimerAction::Pause, 10 * MS_PER_MIN as i64 + 100);
        assert_eq!(step.completed, Some((TimerMode::Break, true)));
        assert_eq!(t.phase, TimerPhase::Idle);
        // Sau khi về Idle, total_ms lấy break_min mới (15 phút).
        assert_eq!(t.total_ms, 15 * MS_PER_MIN);

        // Kiểm format_mm_ss & banner.
        assert_eq!(format_mm_ss(0), "00:00");
        assert_eq!(format_mm_ss(1), "00:01");
        assert_eq!(format_mm_ss(59_000), "00:59");
        assert_eq!(format_mm_ss(59_001), "01:00");
        assert_eq!(format_mm_ss(1_499_000), "24:59");
        assert_eq!(format_mm_ss(1_500_000), "25:00");
        assert_eq!(completion_banner(TimerMode::Focus), "Hết giờ Tập trung!");
        assert_eq!(completion_banner(TimerMode::Break), "Hết giờ Nghỉ!");
    }
}
