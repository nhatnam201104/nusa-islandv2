# Kế hoạch Mốc 6a: Lịch tháng, sự kiện EDS + SQLite, Dải tuần, Pomodoro & Timer trên Lock screen (`m6a-calendar`)

> Ngày lập: 2026-12-06. Đầu vào: `docs/decisions.md`, `docs/adding-a-feature.md`, `docs/protocol.md`, `spikes/notch-window/extension/nook/views/{home,calendar_view}.py` và `art.py`.
> Tham số quy đổi giao diện: `PT_SCALE = 1.25` (`crate::metrics::{pt, pt_px, pt_i32}`).

## 1. Mục tiêu (Goal)

1. **Giao thức `calendar.*` (`crates/nusa-island/src/feature/calendar/protocol.rs` & `docs/protocol.md`)**:
   - Nhận `calendar.config` (`sync_eds`, `focus_min in 5..=60`, `break_min in 1..=30`, `sound`), `calendar.timer_cmd` (`start | pause | resume | reset`), `calendar.add_event` (`title.trim()` khác rỗng `<= 200` ký tự, `end_ts >= start_ts`, `all_day`), và `calendar.delete_event` (`id > 0`).
   - Phát `calendar.timer_state` (chỉ khi đổi pha/mốc/`ready`, **không** phát 1 Hz) và `calendar.timer_done` (`mode`, `play_sound`).
2. **Lưu trữ SQLite cục bộ (`db.rs` + `service.rs`)**:
   - File `$XDG_DATA_HOME/nusa-island/calendar.db`, thư mục `0o700`, file DB + `-wal`/`-shm` `0o600`, `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;`.
   - Bảng `local_events(id, title, start_ts, end_ts, all_day, created_at_ms)` chạy tuần tự qua `gio::spawn_blocking`, suy giảm êm khi mở DB lỗi.
3. **Đồng bộ D-Bus GNOME CalendarServer (`eds.rs`)**:
   - Kết nối `org.gnome.Shell.CalendarServer` (`/org/gnome/Shell/CalendarServer`), gọi `SetTimeRange(since, until, force_reload)` cho vùng `[đầu tháng đang xem - 7 ngày, cuối tháng + 14 ngày]`, lắng nghe `EventsAddedOrUpdated`, `EventsRemoved`, `ClientDisappeared`.
   - Hỗ trợ `start_with_connection(...)` để test đầy đủ bằng `gio::TestDBus`. Thiếu service hoặc tắt `sync_eds` chỉ ghi log `LogLevel::Debug` sạch (không `"error"`/`"failed"`).
4. **Logic thuần (`timer.rs` + `state.rs`) & Điều phối (`mod.rs`)**:
   - Lịch thuần dùng `gtk::glib::DateTime` (`CalendarDate`, `month_grid`, `week_strip`) và máy đếm Pomodoro (`Idle` / `Running` / `Paused`, `Focus` / `Break`).
   - Ngân sách 0 wakeup/giây khi nhàn rỗi: khi `Running` chỉ đặt 1 one-shot timer (`ctx.spawn_local` + `glib::timeout_future(remaining_ms)`) cho thời điểm kết thúc; timer lặp `1000 ms` vẽ lại UI chỉ chạy khi `phase == Running && visible && timer_slot_active`.
   - Hết giờ: về `Idle`, phát `ActivityUpdate { on: true, kind: Short { ms: 3000 } }` (thanh bar `"Hết giờ Tập trung!"` / `"Hết giờ Nghỉ!"`), gửi `CalendarOut::TimerDone` & `CalendarOut::TimerState`.
5. **Giao diện GTK4 (`.nusa-calendar`, 0 `gtk::Button`, `PT_SCALE = 1.25`)**:
   - `HomeSlot::Timer` (`322 × 183 px`): chip `"Tập trung"` / `"Nghỉ"`, đồng hồ `mm:ss`, thước `GskCanvas` chọn phút khi chưa chạy, nút `"Bắt đầu"` / `"Tạm dừng"` / `"Tiếp tục"`, Đặt lại (`view-refresh-symbolic`), Chuông (`audio-volume-high-symbolic` / `audio-volume-muted-symbolic`).
   - `HomeSlot::Week` (`280 × 183 px`): `T{tháng}`, dải 6 ngày quanh hôm nay có chấm xanh cho ngày có sự kiện, tối đa 2 sự kiện hôm nay hoặc `"Hôm nay trống lịch"`, bấm mở `View::Calendar`.
   - `View::Calendar` (`625 × 310 px`): cột trái tiêu đề thứ + ngày + `TUẦN {week}`, chip `"+ Thêm sự kiện"` mở/đóng form gọn (`gtk::Entry` chỉ `set_can_focus`/`grab_focus` khi `visible && calendar_active && form_open`), danh sách cuộn sự kiện (sự kiện cục bộ có chip `×` xoá dùng `PropagationPhase::Capture` + `Claimed`); cột phải `‹` `THÁNG m/yyyy` `›` và lưới `T2..CN`.
6. **Extension (`calendar.js` & `lockscreen.js`)**:
   - `calendar.js`: đồng bộ 4 khoá GSettings sang `calendar.config`, phát âm `'complete'` khi `timer_done.play_sound === true`, xuất `latestTimerState()` và `stats()`.
   - `lockscreen.js`: `WATCHES = ['media', 'calendar']`, `normalizeTimerState` & `extrapolateTimerRemainingMs`, mở rộng `computeLockViewState({ ..., timer = null })` giữ nguyên mặc định `EXPANDED_SIZE = {w: 456, h: 196}` khi `timer === null`, hiển thị timer trên thẻ thu gọn/mở rộng kèm nút `Tạm dừng / Tiếp tục` & `Đặt lại` tôn trọng `lockscreen-controls`.

## 2. Phạm vi file

```text
crates/nusa-island/src/feature/calendar/
  mod.rs             Feature::Calendar, vòng đời, timer one-shot/UI, re-entrancy & privacy
  protocol.rs        CalendarIn / CalendarOut, kiểm biên protocol
  timer.rs           Máy đếm Pomodoro thuần & format mm:ss
  state.rs           Lịch thuần (glib::DateTime) & CalendarState::apply
  db.rs              SQLite local_events (WAL, 0o700/0o600)
  service.rs         Hàng đợi tuần tự gio::spawn_blocking
  eds.rs             D-Bus org.gnome.Shell.CalendarServer + TestDBus tests
  view/
    mod.rs           CSS .nusa-calendar & GskCanvas
    timer_slot.rs    HomeSlot::Timer (322 × 183 px)
    week_slot.rs     HomeSlot::Week (280 × 183 px)
    calendar.rs      View::Calendar (625 × 310 px)
    collapsed.rs     build_collapsed_bar thông báo hết giờ
extension/features/calendar.js
extension/features/lockscreen.js
tests/unit/calendar.test.mjs
tests/unit/lockscreen.test.mjs
tests/headless/harness/calendarSteps.js
tests/headless/harness/lockscreenSteps.js
docs/protocol.md     (chỉ mục ## calendar (Mốc 6a))
docs/milestone-6a-plan.md
```

## 3. Danh sách công việc (`M6a-T0..T7`)

| # | Việc | Trạng thái | Ghi chú |
|---|---|---|---|
| **M6a-T0** | Tạo worktree `/home/nhatnam/.cache/nusa-worktrees/m6a` trên nhánh `m6a-calendar` | ✅ | Xuất phát từ `main` (`726c81a`) |
| **M6a-T1** | Giao thức `calendar/protocol.rs` & `docs/protocol.md` (`## calendar (Mốc 6a)`) | ✅ | Đầy đủ unit test biên & round-trip |
| **M6a-T2** | SQLite `calendar/db.rs` & `calendar/service.rs` | ✅ | WAL, `0o700`/`0o600`, `gio::spawn_blocking` |
| **M6a-T3** | D-Bus `calendar/eds.rs` (`org.gnome.Shell.CalendarServer`) | ✅ | Hỗ trợ `start_with_connection` + `gio::TestDBus` |
| **M6a-T4** | Logic thuần `timer.rs`, `state.rs` & điều phối `mod.rs` | ✅ | 0 timer lặp khi nhàn rỗi/ẩn/đóng Home |
| **M6a-T5** | Giao diện GTK4 `view/{mod,timer_slot,week_slot,calendar,collapsed}.rs` | ✅ | Kiểm tra CSS `.nusa-calendar` & Broadway `:17` |
| **M6a-T6** | Extension `calendar.js`, mở rộng `lockscreen.js`, unit JS & headless steps | ✅ | Toàn bộ test Mốc 5 + Mốc 6a đều xanh |
| **M6a-T7** | Kiểm thử cuối (`cargo test`, `clippy`, `node --test`, Broadway `:17`, `feature-scope.sh`) & commit | ✅ | Xem §4 |

## 4. Kết quả đo kiểm

- **Rust unit/integration tests (`cargo test --locked`):** 311 passed, 0 failed (`nusa-island` lib: 311 passed trong `2.20s`, bao gồm 26 test thuộc `feature::calendar` với `gio::TestDBus` và `SQLite`).
- **Clippy (`cargo clippy --locked --all-targets -- -D warnings`):** 0 lỗi, 0 cảnh báo.
- **Độ phủ kiểm thử đơn vị (`cargo llvm-cov test --locked --summary-only`):**
  - `feature/calendar/protocol.rs`: **100.00%** regions / **100.00%** lines
  - `feature/calendar/db.rs`: **90.73%** regions / **97.52%** lines
  - `feature/calendar/eds.rs`: **91.78%** regions / **91.14%** lines
  - `feature/calendar/timer.rs`: **97.63%** regions / **96.94%** lines
  - `feature/calendar/state.rs`: **96.63%** regions / **97.19%** lines
  - `feature/calendar/service.rs`: **91.61%** regions / **89.09%** lines
- **JS unit tests (`node --test tests/unit`):** 83 passed, 0 failed (`calendar.test.mjs`, `lockscreen.test.mjs`, cùng các suite nền hiện có).
- **Kiểm tra Broadway `:17`:** Chụp ảnh `Home` (`HomeSlot::Timer` + `HomeSlot::Week`, 89 KB), click `Week` mở `View::Calendar` (`42.8 KB`) và đóng `collapsed` (`3.5 KB`), `stderr.log` không có dòng GTK `CRITICAL` hoặc `WARNING`.
- **Kiểm tra phạm vi (`tools/feature-scope.sh`):** Phân tách nhóm `calendar` và `lockscreen` đều thoát mã `0`; `docs/protocol.md` chỉ sửa mục `## calendar (Mốc 6a)`.
