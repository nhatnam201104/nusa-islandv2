# Kế hoạch Mốc 4: Lịch sử Clipboard (`m4-clipboard`)

> Ngày lập: 2026-12-06. Đầu vào: `docs/decisions.md`, `docs/foundation-plan.md`, `docs/adding-a-feature.md`, `docs/protocol.md`.
> Tham số quy đổi giao diện: `PT_SCALE = 1.25` (`crate::metrics::{pt, pt_px, pt_i32}`), gắn vào màn `View::Files` (`625 × 225 px`) trên tab `"Clipboard"`.

## 1. Mục tiêu (Goal)

1. **Theo dõi clipboard an toàn phía extension (`extension/features/clipboard.js`)**:
   - Chỉ lắng nghe `Meta.Selection` (`SELECTION_CLIPBOARD`) và đọc văn bản qua `St.Clipboard.get_text(St.ClipboardType.CLIPBOARD, ...)`.
   - Bỏ qua `PRIMARY`, `owner === null`, MIME `x-kde-passwordManagerHint`, khi `clipboard-enabled == false` hoặc khi `isLocked` (`sessionMode.isLocked || screenShield.locked`).
   - Cắt nội dung ở tối đa **32 KiB UTF-8** mà không rách ranh giới code point; chống vòng lặp một lần khi ghi lại qua `clipboard.write` bằng `suppressedWriteText` + `captureSeq`.
2. **Lưu trữ SQLite riêng tư & bền vững (`crates/nusa-island/src/feature/clipboard/db.rs`)**:
   - File tại `$XDG_DATA_HOME/nusa-island/clipboard.db` (thư mục `0o700`, file DB + `-wal`/`-shm` `0o600`, `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;`).
   - Khử trùng lặp bằng SHA-256 (bảo toàn trạng thái `pinned` khi copy lại), xem trước gộp khoảng trắng tối đa 160 ký tự UTF-8, giữ tối đa `clipboard-max-items` (`10..=1000`, mặc định `200`) mục chưa ghim; mục đã ghim không bị cắt tỉa.
   - Chạy tuần tự qua `gio::spawn_blocking` trên main loop GLib (`service.rs`), suy giảm êm (empty state) khi mở DB thất bại.
3. **Giao diện tab `"Clipboard"` (`View::Files`, `view/mod.rs`)**:
   - `gtk::Entry` tìm kiếm theo thời gian thực + chip `"Xoá hết"` (`gtk::Box` + `GestureClick`, không `gtk::Button`).
   - `GtkScrolledWindow` (`590 × 125 px`, kết thúc tại `y = 195 px` chừa `30 px` bo góc dưới) liệt kê các mục với chip ghim (`★`/`☆`) và xoá (`×`) dùng `PropagationPhase::Capture` + `Claimed` để không kích hoạt nhầm click hàng.
   - Tự vô hiệu hoá / xoá focus `gtk::Entry` khi tab ẩn hoặc layer ẩn; 0 timer, 0 tick callback khi nhàn rỗi; CSS cô lập dưới `.nusa-clipboard` ở `STYLE_PROVIDER_PRIORITY_USER + 1`.

## 2. Phạm vi file

```text
crates/nusa-island/src/feature/clipboard/
  mod.rs          đăng ký Feature::Clipboard (View::Files), vòng đời, re-entrancy & privacy
  protocol.rs     ClipboardIn::{Copied, Config}, ClipboardOut::Write, validate 32 KiB & 10..=1000
  db.rs           SQLite WAL, quyền 0o700/0o600, SHA-256 dedup, preview 160 chars, prune unpinned
  state.rs        máy trạng thái thuần ClipboardState::apply(event, now_ms)
  service.rs      hàng đợi tuần tự gio::spawn_blocking trên GLib MainContext
  view/mod.rs     giao diện GTK4 .nusa-clipboard (Entry + ScrolledWindow + chip Ghim/Xoá/Xoá hết)
extension/features/clipboard.js    module 1 file tự chứa, pure exports + setup(shell) / initAsync
docs/protocol.md                   mục ## clipboard (Mốc 4)
docs/milestone-4-plan.md           tài liệu kế hoạch & kết quả kiểm thử
tests/unit/clipboard.test.mjs      unit test JS (node --test)
tests/headless/harness/clipboardSteps.js   kịch bản kiểm thử headless Mốc 4
```

## 3. Danh sách công việc (`M4-T0..T7`)

| # | Việc | Trạng thái | Kết quả / Ghi chú |
|---|---|---|---|
| **M4-T0** | Tạo nhánh `m4-clipboard` từ `main` (`1a5fba8`) và lập kế hoạch `docs/milestone-4-plan.md` | ✅ | Nhánh `m4-clipboard` tách sạch từ `main` |
| **M4-T1** | Giao thức `clipboard/protocol.rs` & `docs/protocol.md` (`clipboard.copied`, `clipboard.config`, `clipboard.write`) | ✅ | `cargo test` & `cargo clippy` pass |
| **M4-T2** | Lưu trữ SQLite `clipboard/db.rs` (WAL, `0o700`/`0o600`, SHA-256 dedup, preview 160 chars, prune) | ✅ | Unit test `:memory:` & temp dir pass |
| **M4-T3** | Máy trạng thái thuần `clipboard/state.rs` & hàng đợi `clipboard/service.rs` | ✅ | Tuần tự hoá `gio::spawn_blocking`, suy giảm êm khi DB lỗi |
| **M4-T4** | Kết nối `clipboard/mod.rs` & giao diện `clipboard/view/mod.rs` (`.nusa-clipboard`, focus management, 0 `gtk::Button`) | ✅ | Kiểm tra re-entrancy, CSS scope, toạ độ corner clearance |
| **M4-T5** | Extension `extension/features/clipboard.js` & `tests/unit/clipboard.test.mjs` | ✅ | `node --test tests/unit/clipboard.test.mjs`: 4/4 pass |
| **M4-T6** | Headless steps `tests/headless/harness/clipboardSteps.js` | ✅ | **11/11** kiểm tra `clipboard*` pass cả clean & `NUSA_USER_GTK=1` |
| **M4-T7** | Kiểm tra phạm vi `tools/feature-scope.sh`, `make test-rust`, `make test-js`, coverage, headless & `make test-install` | ✅ | Tất cả các cổng Pha 2 đạt ngưỡng (xem §4 bên dưới) |

## 4. Kết quả đo kiểm thực tế (Pha 2)

- **Rust unit tests (`make test-rust` — `cargo test --locked`)**: **`285 passed; 0 failed; 0 ignored`** (trong đó 20 test riêng cho `feature::clipboard::*`).
- **Clippy (`--all-targets -- -D warnings`, debug & `--release`)**: `0` cảnh báo, thoát `0`.
- **JS unit tests (`make test-js` — `node --test tests/unit`)**: **`76/76` pass** (`0` thất bại, trong đó `tests/unit/clipboard.test.mjs`: `4/4` pass).
- **Python tools tests (`make test-tools`)**: **`24/24` pass**.
- **Coverage (`NUSA_BROADWAY_DISPLAY=:14 tools/coverage.sh`)**:
  - Tổng crate (`nusa-island`): **`83.49%` regions / `84.86%` lines / `83.10%` functions** (ngưỡng ≥ 80%).
  - `feature/clipboard/protocol.rs`: **`100.00%` regions / `100.00%` lines** (ngưỡng ≥ 90%).
  - `feature/clipboard/db.rs`: **`90.76%` regions / `98.20%` lines** (ngưỡng ≥ 90%).
  - `feature/clipboard/state.rs`: **`100.00%` regions / `100.00%` lines** (ngưỡng ≥ 90%).
  - `feature/clipboard/mod.rs`: **`91.48%` regions / `91.81%` lines**.
  - `feature/clipboard/service.rs`: **`90.83%` regions / `89.44%` lines**.
- **Headless integration (`tests/headless/run.sh` clean & `NUSA_USER_GTK=1`)**: **`105/105` checks `ok`** trên cả 2 lượt (gồm toàn bộ **11/11** checks `clipboard*`), **`0` `CRITICAL` / `JS ERROR` / `JS WARNING`**, `20` chu kỳ bật/tắt sạch `0` rò rỉ.
- **Install sandbox (`make test-install`)**: **`21/21` checks `ok`** (`glib-compile-schemas --strict --dry-run` & `tests/install/run.sh`).
- **Broadway `:14` visual check (`View::Files` `625 × 225 px`)**: bố cục `gtk::Entry`, chip `"Xoá hết"`, danh sách cuộn `590 × 125 px` (chừa `30 px` bo góc dưới), chip `☆`/`×` căn mép phải và ellipsize tiếng Việt hiển thị sạch, không nền xám theme.
