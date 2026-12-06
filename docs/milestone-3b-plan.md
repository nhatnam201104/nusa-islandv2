# Kế hoạch Mốc 3b: Chọn thiết bị đầu ra âm thanh (`View::MusicOutput`)

> Nhánh: `m3b-output` (tách từ `main`).
> Đầu vào: `docs/milestone-3-plan.md` (Q6), `docs/protocol.md`, `crates/nusa-island/src/feature/media/view/music.rs`, và `spikes/notch-window/extension/nook/views/music.py`.

## 1. Mục tiêu

1. Mở rộng giao thức `system.audio_state` / `system.audio_cmd` để truyền danh sách thiết bị đầu ra âm thanh (`outputs`) và gửi lệnh chọn đầu ra (`set_output`).
2. Dựng màn `View::MusicOutput` (`456 × 464 px` = `pt_px(365.0) × pt_px(371.0)` @ `1,25×`) thuộc `System::contributions()` với 2 chế độ chuyển đổi `"Đầu ra"` | `"Ứng dụng"`, thanh âm lượng Loa chính dùng chung `MixerRow`, danh sách đầu ra (kèm icon symbolic, `origin`, `%` pin Bluetooth khớp từ BlueZ) và nút `"← Nhạc"` quay lại `View::Music`.
3. Nối dữ liệu đầu ra trên `extension/features/system.js` phù hợp API `Gvc.MixerControl` thực tế của GNOME 50 (`get_sinks()` + `lookup_device_from_stream()`, `lookup_output_id()` + `change_output()` / fallback `set_default_sink()`), lắng nghe các tín hiệu `output-added`, `output-removed`, `active-output-update`, không ghi log tên thiết bị/app từ mức `info` trở lên.

## 2. Phạm vi file

- `crates/nusa-island/src/feature/system/protocol.rs`
- `crates/nusa-island/src/feature/system/state.rs`
- `crates/nusa-island/src/feature/system/mod.rs`
- `crates/nusa-island/src/feature/system/view/mod.rs`
- `crates/nusa-island/src/feature/system/view/mixer.rs`
- `crates/nusa-island/src/feature/system/view/output.rs`
- `extension/features/system.js`
- `tests/unit/systemAudio.test.mjs`
- `tests/headless/harness/systemFakeBackend.js`
- `tests/headless/harness/systemSteps.js`
- `docs/protocol.md` (chỉ trong mục `## system (Mốc 3)`)
- `docs/milestone-3b-plan.md`

## 3. Tác vụ & Quyết định kỹ thuật

| # | Tác vụ | Nội dung chính | Trạng thái |
|---|---|---|---|
| **M3b-T1** | Giao thức `protocol.rs` & `docs/protocol.md` | Thêm `AudioOutput { id, name, origin, icon, active }`, mở rộng `SystemIn::AudioState` với `#[serde(default)] outputs` (tương thích ngược JSON cũ), thêm `AudioCmd::SetOutput { id }` & `SystemOut::set_output(id)` | ✅ |
| **M3b-T2** | Trạng thái `state.rs` | Thêm `AudioOutput` có `battery: Option<u8>`, cắt `name`/`origin` theo `MAX_NAME_CHARS = 128`, khử trùng theo `id`; khớp `%` pin Bluetooth từ `bt_devices` (`connected == true`) không phân biệt hoa thường theo `origin` hoặc `name` (kể cả chứa nhau); phát `UpdateMixerView` khi `BluetoothUpdate` làm đổi pin thiết bị đầu ra | ✅ |
| **M3b-T3** | Module & View `mod.rs`, `view/{mod,mixer,output}.rs` | `System::contributions()` đăng ký `View::MusicOutput`; thêm `SystemHandle::select_music_view()` thả `RefCell` trước khi gọi `(ports.select)(View::Music)`; tái sử dụng `MixerRow::new_with_width(is_master, row_w, handle)` cho loa chính và stream ứng dụng rộng `pt_px(341.0)`; dựng `view/output.rs` thuần `Box`/`Label`/`Image`/`Fixed`/`ScrolledWindow` + `GestureClick` dưới CSS `.nusa-system` (không `gtk::Button`), đồng bộ an toàn qua `fixed.downgrade()` | ✅ |
| **M3b-T4** | Extension `extension/features/system.js` | Ánh xạ `outputs` qua `get_sinks()` + `lookup_device_from_stream(sink)`, khử trùng theo `id`, đặt `active`; nối tín hiệu `output-added`, `output-removed`, `active-output-update`; xử lý `set_output` qua `lookup_output_id` + `change_output` hoặc fallback `get_sinks`/`lookup_stream_id` + `set_default_sink` | ✅ |
| **M3b-T5** | Unit test, Headless & Broadway `:16` | Thêm test Rust (`protocol.rs`, `state.rs`, `mod.rs`, `view/mod.rs`, `view/output.rs`), test JS (`tests/unit/systemAudio.test.mjs`), mở rộng `systemFakeBackend.js` & `systemSteps.js` kiểm tra luồng `View::Music` → nút Loa → `View::MusicOutput` → chọn sink 2 → `"← Nhạc"` → reset về Home & ẩn | ✅ |

## 4. Kết quả kiểm chứng

- **Rust unit tests (`cargo test --locked`)**: 289/289 tests passed.
- **Rust lint (`cargo clippy --locked --all-targets -- -D warnings`)**: passed, 0 warnings.
- **JS unit tests (`node --test tests/unit`)**: 79/79 tests passed.
- **Broadway `:16` (`View::MusicOutput` `456 × 464`)**: `001-music-output.png` (`1380 × 528`, RGBA) hiển thị đúng nút `"← Nhạc"`, cụm chuyển `"Đầu ra" | "Ứng dụng"`, thanh loa chính, `.square-blue` (`#2f8cff`), không lọt nền CSS trong `GtkScrolledWindow` (`(0, 0, 0, 255)` tại vùng trống), ngoài viền notch trong suốt (`alpha = 0`), 0 GTK warning/critical.
- **Headless GNOME Shell 50.1 (`NUSA_TEST_CYCLES=2 tests/headless/run.sh`)**: 106/106 checks passed (`passed: True`), gồm `systemMusicOutputSelection: True`, 0 CRITICAL / JS ERROR / JS WARNING.
- **Kiểm tra phạm vi (`tools/feature-scope.sh system main`)**: exit `0` (chỉ sửa file thuộc `system` và mục `## system` trong `docs/protocol.md`).
