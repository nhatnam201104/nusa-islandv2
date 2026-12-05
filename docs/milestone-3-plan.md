# Kế hoạch Mốc 3: Hệ thống & OSD (`m3-system`)

> Ngày lập: 2026-12-06. Đầu vào: `docs/decisions.md`, `docs/foundation-plan.md`, `docs/adding-a-feature.md`, `docs/protocol.md`, và các màn mẫu trong `spikes/notch-window/extension/nook/views/{collapsed,home}.py`.
> Spike là **mẫu hành vi và toạ độ**, viết lại bằng Rust. Dữ liệu giả của spike (`fake.py`) không vào sản phẩm.

## 1. Mục tiêu (Goal)

1. **OSD thu gọn mở rộng bề ngang**: Khi đổi âm lượng/mute, mic, độ sáng màn hình, cắm/rút sạc, pin yếu, hoặc thiết bị Bluetooth kết nối/ngắt → chặn OSD gốc của GNOME Shell (khi notch đang hiện) và mở notch thu gọn ở bề ngang OSD rộng hơn (`312 × 34`) với `ActivityKind::Short { ms: 1500 }` (icon bên trái, tên/thanh mức ở giữa, `%` bên phải). Hết hạn `1500 ms` thì tự co về `232 × 34` trả lại nhạc (nếu đang phát) hoặc ẩn sau `hide-delay`.
2. **Ô `HomeSlot::Mixer` trên màn Home** (`x = 484..654`): Hàng 1 cố định là Loa chính; vùng 2 hàng dưới (`cy = 73, 104`) hiện các ứng dụng đang phát âm thanh và **cuộn dọc được nếu có > 2 ứng dụng**. Kéo/bấm thanh để đổi âm lượng, bấm icon để mute.
3. **Ô `HomeSlot::Meters` trên màn Home** (`x = 655..825`): 2 thẻ CPU (`x = 665`, xanh lá, biểu đồ đường 14 mẫu) và RAM (`x = 744`, vàng, biểu đồ miền 10 mẫu) cỡ `71 × 106` ở `y = 27.5`. Lấy mẫu `/proc/stat` & `/proc/meminfo` mỗi `1000 ms` **chỉ khi `HomeSlot::Meters` đang active và layer đang visible**; đóng màn Home thì **0 timer**.

## 2. Ngoài phạm vi

| Thứ | Vì sao / thuộc mốc nào |
|---|---|
| Chọn thiết bị đầu ra (`View::MusicOutput` `365 × 371` và nút Loa trên màn `Music`) | **Hoãn sang Mốc 3b** sau khi Mốc 2 đã merge vào `main` (Q6) |
| Chặn OSD khi đang fullscreen / overview, hoặc OSD đặc biệt (Wacom pad OSD…) | Giữ nguyên OSD gốc của GNOME (Q4) |
| Bật/tắt Bluetooth adapter hoặc ghép đôi thiết bị mới | Thuộc về GNOME Quick Settings |

## 3. Điều kiện bắt đầu

| # | Điều kiện | Kiểm |
|---|---|---|
| B1 ✅ | Nhánh lõi `core/osd-collapsed` đã vào `main` (`11b35f9`): `Feature::collapsed_width()` & `Feature::build_collapsed_bar()`, `metrics::OSD_COLLAPSED_WIDTH = 312.0`, và `tests` lõi đã khoanh vùng placeholder (`4f369c9`) | `cargo test --locked` và `tools/feature-scope.sh system main` = 0 |
| B2 ✅ | Phạm vi `system` trong `tools/feature-scope.txt` cho phép `crates/nusa-island/src/feature/system/**`, `extension/features/system.js`, `tests/unit/system*`, `tests/headless/harness/system*`, `docs/milestone-3-plan.md` | Đã chốt trong `tools/feature-scope.txt` |
| B3 ✅ | Các điểm thiết kế Q1–Q7 (§5) đã chốt (2026-12-06) | Đánh ✅ trong bảng §5 |

Làm trong worktree riêng `../nusa-m3-system`, nhánh `m3-system`, cổng Broadway `NUSA_BROADWAY_DISPLAY=:13` (port `8093`). Trước **mỗi** lần merge: `tools/feature-scope.sh system main` = 0 lỗi. Không sửa `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/decisions.md` hoặc bất kỳ file lõi nào.

## 4. Phạm vi file

```text
crates/nusa-island/src/feature/system/
  mod.rs              đăng ký feature, contributions (HomeSlot::{Mixer, Meters}, collapsed OSD) (M3-T1, T4, T5)
  protocol.rs         SystemIn / SystemOut, test                                                (M3-T1)
  meters.rs           parser thuần /proc/stat & /proc/meminfo + bộ đệm sparkline, test          (M3-T2)
  state.rs            SystemState::apply(event, now_ms) -> (Self, Vec<Effect>): thuần, test     (M3-T3)
  service.rs          gio D-Bus (UPower, BlueZ) + timer 1000 ms cho Meters + TestDBus           (M3-T4)
  view/mod.rs         CSS .nusa-system và helper dựng widget                                    (M3-T5)
  view/collapsed.rs   widget OSD thu gọn mở rộng 312 × 34 (icon + thanh mức / nhãn + %)         (M3-T5)
  view/meters.rs      ô CPU & RAM 2 thẻ 71×106 + chip_glyph + sparkline GSK                     (M3-T6)
  view/mixer.rs       ô Mixer: hàng 1 Loa chính + vùng cuộn 2 hàng ứng dụng                     (M3-T7)
extension/features/system.js               Gvc mixer + chặn Main.osdWindowManager               (M3-T8, T9)
extension/schemas/...gschema.xml           chỉ sửa trong khối comment của system                (M3-T8)
tests/unit/system*.test.mjs                test thuần cho OSD filter & Gvc state mapper         (M3-T8, T9)
tests/headless/harness/systemSteps.js      kịch bản headless Mốc 3                              (M3-T10)
tests/headless/harness/systemFakeBackend.js giả lập OSD / sink / sink-input trong harness       (M3-T10)
docs/protocol.md                           chỉ sửa mục "## system (Mốc 3)"                      (M3-T1)
docs/perf-baseline.md                      chỉ sửa mục "## Mốc 3: Hệ thống & OSD"               (M3-T11)
docs/milestone-3-plan.md                   file kế hoạch chính thức                             (M3-T0)
```

## 5. Các điểm đã chốt (2026-12-06)

| # | Chủ đề | Quyết định đã chốt |
|---|---|---|
| **Q1** | Nguồn Âm thanh / Mixer & chặn OSD | ✅ **Extension JS (`Volume.getMixerControl()` của `gi://Gvc` + `Main.osdWindowManager`)** gửi `system.audio_state` & `system.osd` sang Rust; nhận lệnh `system.audio_cmd` từ Rust. Không cài thêm gói C hay crate mới |
| **Q2** | Nguồn Pin (UPower) & Bluetooth (BlueZ) | ✅ **Rust `feature/system/service.rs` qua `gio` D-Bus** (`org.freedesktop.UPower` `DisplayDevice` + `org.bluez` `ObjectManager`), cho phép tiêm `DBusConnection` để test bằng `gio::TestDBus` như Mốc 2 |
| **Q3** | Kích thước notch thu gọn khi hiện OSD | ✅ **Mở rộng bề ngang riêng cho OSD** (`OSD_COLLAPSED_WIDTH = 312.0` qua `Feature::collapsed_width()` & `Feature::build_collapsed_bar()`) để đủ chỗ vẽ icon + thanh mức / tên thiết bị + `%` |
| **Q4** | Hành vi chặn OSD gốc khi fullscreen / overview | ✅ **Chỉ chặn khi layer notch đang visible** (và khoá GSettings `system-takeover-osd = true`); lúc fullscreen / overview thì để OSD gốc của GNOME hiện bình thường |
| **Q5** | Ô Mixer khi có > 2 ứng dụng phát âm | ✅ **Hàng 1 cố định Loa chính; vùng 2 hàng dưới hiện danh sách app và cuộn dọc được** (`GtkScrolledWindow` ẩn thanh cuộn, cao vừa 2 hàng) khi có > 2 ứng dụng |
| **Q6** | Chọn thiết bị đầu ra (`music-output`) | ✅ **Hoãn toàn bộ sang Mốc 3b sau khi Mốc 2 merge** để `m2-media` và `m3-system` độc lập 100% |
| **Q7** | Chu kỳ lấy mẫu CPU/RAM | ✅ **`1000 ms`** (14 mẫu CPU, 10 mẫu RAM), **chỉ chạy khi `HomeSlot::Meters` đang active và `visible == true`**; đóng Home dừng ngay timer |

## 6. Danh sách việc (thứ tự thực hiện)

Mỗi việc xong khi **lệnh kiểm** đạt. Mỗi việc một commit `feat(system): M3-Tn <mô tả>`. Mọi việc có Rust đều kèm `cargo clippy --locked --all-targets -- -D warnings`.

| # | Việc | Lệnh kiểm |
|---|---|---|
| **M3-T0 ✅** | Khởi tạo worktree `../nusa-m3-system` nhánh `m3-system`, ghi `docs/milestone-3-plan.md`, cấu hình `NUSA_BROADWAY_DISPLAY=:13` | `cargo test --locked` đạt; `tools/feature-scope.sh system main` = 0 |
| **M3-T1 ✅** | Giao thức `feature/system/protocol.rs`: `SystemIn::{Osd, AudioState}` (ext → Rust) và `SystemOut::AudioCmd` (Rust → ext: `set_volume`, `set_mute`, `set_stream_volume`, `set_stream_mute`); mục `## system` trong `docs/protocol.md`; đăng ký `mod.rs` | `cargo test -p nusa-island feature::system::protocol`, coverage ≥ 90% |
| **M3-T2 ✅** | `meters.rs`: hàm thuần tính `%` CPU từ hai bản chụp `/proc/stat` và `%` RAM từ `/proc/meminfo`, bộ đệm vòng cố định (14 mẫu CPU, 10 mẫu RAM) | `cargo test system::meters`, coverage ≥ 95% (mẫu đầu delta = 0, tràn số, định dạng lạ không panic) |
| **M3-T3 ✅** | `state.rs` thuần: `SystemState::apply(event, now_ms) -> (Self, Vec<Effect>)`. Hợp nhất `Osd` (volume/mic/brightness), `Power` (cắm/rút sạc, mức cảnh báo pin yếu), `Bluetooth` (thiết bị vừa kết nối/ngắt kèm `%` pin nếu có), `AudioState`, `MetersTick`, `UserAudioCmd`. Khử lặp (chỉ phát khi đổi, mỗi sự kiện OSD phát `ActivityKind::Short { ms: 1500 }`) | `cargo test system::state`, coverage ≥ 90% (OSD liên tiếp gia hạn 1500 ms, cắm sạc lúc khởi động lần đầu không báo giả, >2 app giữ đúng thứ tự) |
| **M3-T4 ✅** | `service.rs`: kết nối `gio::DBusConnection` (mặc định System Bus, tiêm bus riêng trong test với `gio::TestDBus`) theo dõi `UPower` `DisplayDevice` & `BlueZ` `ObjectManager`; quản lý timer `1000 ms` đọc `/proc` **chỉ bật khi `HomeSlot::Meters` active và `visible == true`** | `cargo test system::service`: giả lập cắm sạc / pin yếu / BT kết nối → đúng state; `set_active(HomeSlot::Meters, false)` hoặc `set_visible(false)` → **0 timer, 0 subscription còn sót** |
| **M3-T5 ✅** | `view/mod.rs` + `view/collapsed.rs`: dựng widget OSD rộng `312 × 34` dưới `.nusa-system` — icon theo trạng thái bên trái, thanh mức (cho volume/mic/brightness) hoặc tên thiết bị/trạng thái (cho BT/pin) ở giữa, chữ `%` bên phải | `NUSA_BROADWAY_DISPLAY=:13`: khớp bố cục ở các loại OSD; đứng yên = **0 khung vẽ lại** |
| **M3-T6 ✅** | `view/meters.rs` (`HomeSlot::Meters`): 2 thẻ CPU (`x = 665`, xanh lá) & RAM (`x = 744`, vàng) cỡ `71 × 106` tại `y = 27.5` theo `views/home.py`, vẽ `chip_glyph` và `sparkline` bằng `gsk::PathBuilder` | Broadway `:13`: khớp toạ độ `views/home.py` ±1 px; đóng Home 8 s → **0 khung, 0 lần đọc `/proc`** |
| **M3-T7 ✅** | `view/mixer.rs` (`HomeSlot::Mixer`): hàng 1 cố định Loa chính (`x = 494, cy = 42, 151 × 25`), vùng dưới cao vừa 2 hàng (`cy = 73, 104`) bọc `GtkScrolledWindow` cuộn dọc mượt khi có > 2 ứng dụng; kéo/bấm chỉnh mức (tiết lưu gửi tin), bấm icon mute | Broadway `:13`: khớp toạ độ ±1 px với ≤ 2 app và > 2 app; kéo thanh trượt sinh đúng `SystemOut::AudioCmd` |
| **M3-T8 ✅** | Extension — chặn OSD: hàm thuần phân loại OSD (`volume`/`mic`/`brightness`) + điều kiện chặn (`visible && takeoverEnabled`), nối vào `Main.osdWindowManager` trong `extension/features/system.js`, thêm khoá `system-takeover-osd` vào khối `system` của `gschema.xml` | `node --test tests/unit/systemOsd.test.mjs` (đủ nhánh chặn / cho qua khi fullscreen / khôi phục hàm gốc trong `destroy()`) |
| **M3-T9 ✅** | Extension — `Gvc` Audio/Mixer: nối `Volume.getMixerControl()` trong `extension/features/system.js`, gửi lại `system.audio_state` trong `onClientReady()`, thực thi `system.audio_cmd`, gỡ toàn bộ signal khi `destroy()` | `node --test tests/unit/systemAudio.test.mjs` (lọc stream hệ thống/rỗng, gom sự kiện dồn dập, `destroy` sạch, không log tên app cá nhân ở mức `info`) |
| **M3-T10 ✅** | Headless Mốc 3: `systemSteps.js` + `systemFakeBackend.js` kiểm tra: bắn OSD khi notch ẩn → mở rộng `312 × 34` trong 1500 ms rồi ẩn sau `hide-delay`; OSD khi fullscreen → notch không hiện, OSD gốc chạy; mở Home → đủ ô Mixer (cuộn > 2 app) & Meters; đóng Home → 0 timer; `kill -9` client → đồng bộ lại `audio_state`; bật/tắt 20 vòng | `tests/headless/run.sh` hai lượt (sạch + kèm extension người dùng): mọi check đạt, 0 CRITICAL / JS ERROR / JS WARNING |
| **M3-T11 ⏸** | Hiệu năng A/B trên phiên thật (chạy tuần tự sau Mốc 2, để hoãn đến pha đo tổng hợp), ghi vào mục `## Mốc 3` trong `docs/perf-baseline.md`, kiểm `tools/feature-scope.sh system main` = 0 lỗi | Đạt mọi ngưỡng `decisions.md` ở 144 Hz & 60 Hz; đóng Home nhàn rỗi ≤ 0,5% CPU client, 0 timer |

## 7. Ghi chú từng việc

### Ghi chú M3-T0
- Worktree `../nusa-m3-system` (nhánh `m3-system`) tách từ `main` (`4f369c9`, đã có sẵn `core/osd-collapsed` và khoanh vùng test placeholder).

### Ghi chú M3-T1
- Đã định nghĩa `SystemIn::{Osd, AudioState}` (kiểm tra `level`/`volume` hữu hạn trong `[0.0, 1.5]`) và `SystemOut::AudioCmd` (`set_volume`, `set_mute`, `set_stream_volume`, `set_stream_mute`) trong `protocol.rs` và `docs/protocol.md`.

### Ghi chú M3-T2
- `meters.rs` cung cấp `parse_cpu_stat`, `cpu_percent`, `cpu_percent_since`, `parse_meminfo_percent`, `SampleRing<N>` (14 mẫu CPU, 10 mẫu RAM) và `MetersSnapshot`. Đã kiểm mẫu đầu delta = 0, reset/wrap bộ đếm, `/proc/meminfo` thiếu `MemAvailable` dùng dự phòng, dữ liệu hỏng không panic.

### Ghi chú M3-T3
- `state.rs` cài đặt `SystemState::apply(event, now_ms)` bất biến hoàn toàn cho `Osd`, `PowerUpdate` (chặn false OSD trên desktop `is_present == false` và lúc khởi động), `BluetoothUpdate`, `AudioState` (giữ nguyên thứ tự > 2 app, cắt tên 128 ký tự, khử lặp), `MetersTick` và `UserAudioCmd`.

### Ghi chú M3-T4
- `service.rs` sử dụng `gio::DBusConnection` (mặc định `BusType::System`, hỗ trợ `start_with_connection` cho `gio::TestDBus`) theo dõi `UPower` `DisplayDevice` & `BlueZ` (`ObjectManager` + `Device1`/`Battery1`), và timer `1000 ms` đọc `/proc/stat` + `/proc/meminfo` chỉ chạy khi `visible && meters_active`.
- `mod.rs` khai báo `System::contributions()` (`Mixer`, `Meters`, `collapsed: true`), `collapsed_width() -> Some(312.0)`, thả mọi borrow `RefCell` trước khi gọi `Ports`/observer, và cung cấp `SystemHandle` (`pub(super)`) cho lớp `view/` ở M3-T5..T7.

### Ghi chú M3-T5..T7
- `view/mod.rs` cài đặt CSS `.nusa-system` đúng một lần cho mỗi `gdk::Display` ở mức `PRIORITY_USER + 1`, cung cấp widget vẽ `GskCanvas` trên `gtk::Snapshot` và tuyệt đối không dùng `gtk::Button`.
- `view/collapsed.rs` dựng thanh OSD `312 × 34` (tự giãn theo `hexpand` khi ghép thanh dock), không tạo timer/tick callback, cập nhật thuần qua `subscribe_osd`.
- `view/meters.rs` dựng 2 thẻ CPU (`x = 665`) và RAM (`x = 744`) trong `HomeSlot::Meters` khớp toạ độ `views/home.py` ±1 px, vẽ `chip_glyph` và `sparkline` bằng `gsk::PathBuilder` với điều kiện bảo vệ `h - top > 0.0` cho `append_linear_gradient`.
- `view/mixer.rs` dựng hàng Loa chính cố định + `GtkScrolledWindow` (`kinetic_scrolling = false`, `PolicyType::External`) chứa các stream ứng dụng; mỗi hàng `151 × 25` hỗ trợ click icon mute (`cx = 13`) và kéo/bấm thanh mức (`x >= 24`, tiết lưu ≥ 40 ms khi kéo, luôn gửi giá trị cuối khi thả), cập nhật tại chỗ khi ID khớp để không làm đứt `GestureDrag`.

### Ghi chú M3-T8..T10
- `extension/features/system.js` + `gschema.xml` chặn `Main.osdWindowManager.{show,showAll}` trên màn hình chính khi `system-takeover-osd && visible` (chuyển tiếp màn hình phụ, cho qua khi fullscreen/overview, khôi phục nguyên trạng trong `destroy()`), và kết nối `Volume.getMixerControl()` (`get_sink_inputs()`, lọc event/virtual, gom sự kiện 20 ms, đồng bộ lại trong `onClientReady()`).
- Kiểm thử đơn vị `tests/unit/systemOsd.test.mjs` & `tests/unit/systemAudio.test.mjs` đạt, `tests/headless/run.sh` đạt cả hai lượt (sạch và kèm theme GTK4 + 6 extension người dùng) với `windowDamaged = 0, stageFrames = 0, clientTicks = 0` khi đóng Home ở trạng thái nghỉ.
