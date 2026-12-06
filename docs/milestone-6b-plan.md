# Kế hoạch Mốc 6b: Khay tệp kéo-thả (`m6b-tray`)

> Ngày lập: 2026-12-06. Đầu vào: `docs/decisions.md`, `docs/foundation-plan.md`, `docs/adding-a-feature.md`, `docs/protocol.md`, `spikes/notch-window/extension/nook/views/tray.py`, `extension/revealPolicy.js`.
> Tham số quy đổi giao diện: `PT_SCALE = 1.25` (`crate::metrics::{pt, pt_px, pt_i32}`), đăng ký màn `View::Tray` (`561 × 153 px` = `pt_px(449.0) × pt_px(122.0)`) trên tab `"Khay"` (index `3`).

## 1. Mục tiêu (Goal)

1. **Giao thức bảo mật `tray.*` (`crates/nusa-island/src/feature/tray/protocol.rs` & `docs/protocol.md`)**:
   - `TrayIn`: `tray.dnd_hover { active }`, `tray.config { enabled, max_items }` (mặc định `enabled = true`, `max_items = 50`, kiểm biên `10..=200`), `tray.add_uris { uris }` (tối đa `64` URI/lần, mỗi URI `<= 4096` byte và phải bắt đầu bằng `file://`), `tray.clear`.
   - `TrayOut`: chỉ có `tray.status { count }`; tuyệt đối không phát đường dẫn tệp hay tên tệp ra stdout hoặc log mức `info+`.
2. **Lưu trữ SQLite riêng tư & bền vững (`db.rs` + `service.rs`)**:
   - File tại `$XDG_DATA_HOME/nusa-island/tray.db` (thư mục `0o700`, file DB và `-wal`/`-shm` `0o600`, `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;`).
   - Bảng `tray_items(id, uri UNIQUE, display_name, mime_type, added_at_ms)`.
   - Khi `Load` và `AddUris`: giải mã URI cục bộ bằng `glib::filename_from_uri`, bỏ qua nếu không giải mã được hoặc tệp không tồn tại trên đĩa, đoán MIME bằng `gio::content_type_guess(Some(&path), None)` (không sao chép hay đọc nội dung tệp gốc), cắt `display_name` an toàn theo UTF-8, upsert theo `uri` và cắt tỉa giữ tối đa `max_items` mục mới nhất.
   - Hàng đợi tuần tự qua `gio::spawn_blocking` trên `glib::MainContext::ref_thread_default()`, suy giảm êm (empty state) khi mở DB thất bại.
3. **Trạng thái & giao diện GTK4 (`state.rs`, `mod.rs`, `view/mod.rs`)**:
   - `Tray::contributions()` cấp `View::Tray` (`home_slots: []`, `collapsed: false`).
   - Khi nhận `tray.dnd_hover { active: true }` với `enabled == true`, gọi `(ports.select)(View::Tray)` ngoài mọi `RefCell` borrow; phát `tray.status { count }` sau `Loaded`/`DbSynced`/khởi tạo ngoài main loop.
   - CSS cô lập dưới `.nusa-tray` ở `STYLE_PROVIDER_PRIORITY_USER + 1`, không dùng `gtk::Button`, bỏ nền `scrolledwindow > viewport`.
   - Khung nét đứt `.dash` tại `(pt(8.0), pt(26.5), size.width - pt(16.0), pt(87.5))` gắn `gtk::DropTarget` nhận `gdk::FileList` và `glib::Type::STRING` (`text/uri-list` / dòng `file://...`), thêm `.dash-active` khi kéo vào; nút `"Xoá hết"` tại `(pt(372.0), pt(4.0), pt(69.0), pt(18.0))` chỉ hiện khi có ít nhất 1 mục.
   - Trạng thái rỗng: icon `folder-download-symbolic` (`pt_i32(18.0)`) + `"Thả tệp vào đây"`.
   - Trạng thái có tệp: `GtkScrolledWindow` ngang chứa thẻ `105 × 90 px` (`pt_px(84.0) × pt_px(72.0)`): thumbnail an toàn cho ảnh `<= 8 MiB` qua `gdk::Texture::from_file` (fallback icon MIME qua `gio::content_type_get_symbolic_icon`), tên `EllipsizeMode::Middle`, chip `×` dùng `PropagationPhase::Capture` + `Claimed`, click mở bằng `gio::AppInfo::launch_default_for_uri_future`, kéo ngược ra app khác bằng `gtk::DragSource` (`COPY`, `gdk::FileList`).
4. **Theo dõi DND phía extension (`extension/features/tray.js`)**:
   - Thuần JS ở top-level để chạy thẳng `node --test`.
   - Đồng bộ 3 khoá GSettings `tray-enabled`, `tray-dnd-auto-open`, `tray-max-items` qua `tray.config` khi thay đổi và khi `onClientReady()`.
   - Lắng nghe `Meta.Selection` (`SELECTION_DND`, chỉ bật `dndActive` khi `selectionSource !== null`, bỏ qua kéo cửa sổ thường có `owner === null`).
   - Khi `dndActive && trayEnabled && trayDndAutoOpen && !isLocked && !overviewVisible && !primaryInFullscreen` và con trỏ ở dải giữa mép trên (`290 px` quanh tâm monitor, `y <= panelHeight + 4`), hẹn timer `250 ms` gửi tuần tự `tray.dnd_hover(true)` → `reveal(true, 'hover')` → `open('click')`; huỷ timer ngay khi kết thúc DND, con trỏ rời sớm, khoá máy, overview, fullscreen, hoặc `destroy()`.
   - Xuất `_setDndActiveForTest` và `stats()` (`{itemCount, dndOpenCount, dndActive}`).

## 2. Phạm vi file

```text
crates/nusa-island/src/feature/tray/
  mod.rs          đăng ký Feature::Tray (View::Tray), SelectView, re-entrancy & privacy
  protocol.rs     TrayIn::{DndHover, Config, AddUris, Clear}, TrayOut::Status { count }
  db.rs           SQLite WAL, quyền 0o700/0o600, filename_from_uri, content_type_guess, parse_uri_list
  state.rs        máy trạng thái thuần TrayState::apply(event, now_ms)
  service.rs      hàng đợi tuần tự gio::spawn_blocking trên GLib MainContext, lọc stale khi Load
  view/mod.rs     giao diện GTK4 .nusa-tray (DropTarget, DragSource, thumbnail <= 8 MiB, Capture ×)
extension/features/tray.js         theo dõi SELECTION_DND, CursorTracker, timer 250 ms, 3 khoá GSettings
docs/protocol.md                   mục ## tray (Mốc 6b)
docs/milestone-6b-plan.md          tài liệu kế hoạch & kết quả kiểm chứng
tests/unit/tray.test.mjs           unit test JS (node --test)
tests/headless/harness/traySteps.js   kịch bản kiểm thử headless Mốc 6b
```

## 3. Kết quả kiểm chứng

- **Rust unit tests (`cargo test --locked`)**: **`306 passed; 0 failed; 0 ignored`** (trong đó **`21` unit test** riêng cho `feature::tray::*`).
- **Clippy (`cargo clippy --locked --all-targets -- -D warnings`, debug & `--release`)**: `0` cảnh báo, thoát `0`.
- **Coverage (`cargo llvm-cov --locked -p nusa-island --summary-only -- feature::tray`)**:
  - `feature/tray/protocol.rs`: **`99.12%` regions / `100.00%` functions / `98.92%` lines**.
  - `feature/tray/db.rs`: **`92.05%` regions / `97.62%` functions / `98.20%` lines**.
  - `feature/tray/state.rs`: **`100.00%` regions / `100.00%` functions / `100.00%` lines**.
  - `feature/tray/service.rs`: **`92.40%` regions / `91.07%` lines**.
  - `feature/tray/mod.rs`: **`81.40%` regions / `82.25%` lines**.
- **JS unit tests (`node --test tests/unit`)**: **`81/81` pass** (trong đó `tests/unit/tray.test.mjs`: `4/4` pass).
- **Python tools tests (`tests/tools`)**: **`24/24` pass**.
- **Broadway `:18` visual check (`View::Tray` `561 × 153 px`)**: đã kiểm tra ảnh chụp cả trạng thái rỗng (`001-tray.png`) lẫn có thẻ tệp kèm thumbnail PNG và MIME icon (`003-tray.png`), `0` warning GTK trên stderr, khung `.dash` cắt overflow bo góc sạch sẽ.
- **Headless integration (`tests/headless/run.sh`)**: **`113/113` checks `ok`** (gồm **`8/8` checks `tray*`**: `trayFeatureRegistered`, `trayAddUrisUpdatesStatus`, `trayTabOpensView`, `trayDbPermissions`, `trayDbPersistsAcrossCrash`, `trayDndAutoOpensDirectly`, `trayClearEmptiesItems`, `trayReturnedHomeAndConcealed`), `0` `CRITICAL`/`JS ERROR`/`JS WARNING`, `20` chu kỳ enable/disable sạch `0` rò rỉ.
- **Phạm vi file (`tools/feature-scope.sh tray main`)**: thoát `0`.
