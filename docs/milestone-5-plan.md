# Kế hoạch Mốc 5: Màn hình khoá (`m5-lockscreen`)

> Ngày lập: 2026-12-06. Đầu vào: `docs/decisions.md`, `docs/adding-a-feature.md`, `docs/protocol.md` (`## media (Mốc 2)` & `## lockscreen (Mốc 5)`), và nền Pha 0 trên `main` (`1a5fba8`).

## 1. Mục tiêu (Goal)

1. Khi máy đang khoá (`Main.sessionMode.isLocked || Main.screenShield.locked`), `lockscreen-enabled == true` và có player đang phát/tạm dừng (`media.state` không phải `stopped`/`player: null`), hiển thị widget `St` (`nusaLockscreenLayer`) căn giữa mép trên `primaryMonitor`, nằm trên `Main.layoutManager.screenShieldGroup`.
2. Mặc định hiển thị thẻ thu gọn **`290 × 43 px`** (ảnh bìa `27 × 27 px`, tên bài cắt gọn, ký hiệu trạng thái `▶`/`⏸`). Bấm vào để mở rộng thành thẻ điều khiển Media **`456 × 196 px`** (ảnh bìa `68 × 68 px`, tên bài, nghệ sĩ, nút thu gọn `▴`, thanh tiến độ kèm nhãn thời gian, 3 nút `prev`/`play_pause`/`next`).
3. Cho phép tua trực tiếp trên thanh tiến độ (`track.transform_stage_point`) và gửi `media.control` khi `lockscreen-controls == true` và `media.can[...]` cho phép.
4. Tuyệt đối không lộ cửa sổ GTK4 (đã ẩn bởi `extension/visibility.js`) hay dữ liệu Clipboard khi khoá máy; chạy `0` timer khi mở khoá, thu gọn, tạm dừng, ẩn, hoặc không có media.

## 2. Ngoài phạm vi

| Thứ | Vì sao / thuộc mốc nào |
|---|---|
| Thêm tin giao thức mới hoặc sửa Rust `crates/nusa-island/` | Dùng lại hoàn toàn `media.state` và `media.control` từ Mốc 2 |
| Đọc/hiển thị Clipboard trên màn hình khoá | Cấm tuyệt đối theo yêu cầu bảo mật; Mốc 5 không import `St.Clipboard` / `Meta.Selection` |
| Sửa `extension/session.js`, `extension/featureRouter.js`, `extension/visibility.js` | Nền Pha 0 đã có sẵn `WATCHES = ['media']` và `session-modes: ["user", "unlock-dialog"]` |

## 3. Phạm vi file (`tools/feature-scope.txt`)

```text
extension/features/lockscreen.js          module ESM tự chứa (PREFIX='lockscreen', WATCHES=['media'])
tests/unit/lockscreen.test.mjs            unit test thuần JS + mock shell
tests/headless/harness/lockscreenSteps.js kịch bản kiểm thử headless Mốc 5
docs/milestone-5-plan.md                  file kế hoạch và ghi nhận kết quả Mốc 5
```

## 4. Kiến trúc & Quyết định kỹ thuật

- **Tách hàm thuần ở đầu file:** `COLLAPSED_SIZE`, `EXPANDED_SIZE`, `normalizeMediaState`, `extrapolatePositionMs`, `formatDurationMs`, `computeLockViewState`, `computeTopCenterPosition` không dùng `gi://` hay `resource:///` ở top-level để chạy trực tiếp bằng `node --test`.
- **Nạp động cho GNOME Shell 50:** `initAsync()` nạp `gi://Clutter`, `gi://Gio`, `gi://GLib`, `gi://Pango`, `gi://St`, `resource:///org/gnome/shell/ui/main.js` với kiểm tra `if (destroyed) return;` ngay sau `await Promise.all(...)`; hỗ trợ tiêm `shell` đồng bộ cho unit test.
- **Thứ tự tầng & theme-immune:** `nusaLockscreenLayer` (`St.Widget` + `Clutter.BinLayout`) chèn trên `Main.layoutManager.screenShieldGroup` trong `uiGroup` kèm listener `'child-added'` kiểu `notchLayer.js`; toàn bộ giao diện dùng inline CSS `style` nền tối để không phụ thuộc GTK/Shell theme; dùng `orientation: Clutter.Orientation.*` (tránh thuộc tính `vertical` đã deprecated trên `St.BoxLayout` GNOME 50).
- **Ảnh bìa an toàn:** kiểm tra `GLib.file_test(art, IS_REGULAR)` / `query_exists(null)` trước khi tạo `Gio.FileIcon`; thiếu hoặc đã xoá cache thì rơi về icon `'audio-x-generic-symbolic'`.
- **Ngân sách timer & riêng tư:** tối đa 1 `GLib.timeout_add(PRIORITY_DEFAULT, 1000, ...)` chỉ chạy khi `isLocked && expanded && status === 'playing'`; huỷ ngay khi mở khoá, thu gọn, `paused`/`stopped`, `!enabled`, `onClientReady()`, hoặc `destroy()`. Không bao giờ ghi `title`/`artist` ở mức trên `debug`.

## 5. Danh sách việc (`M5-T0..T4`)

| # | Việc | Trạng thái | Ghi chú & Kết quả |
|---|---|---|---|
| **M5-T0** | Tạo nhánh `m5-lockscreen` từ `main` (`1a5fba8`), rà soát hợp đồng giao thức `media.*` & phạm vi file | ✅ | Đúng phạm vi `tools/feature-scope.txt` |
| **M5-T1** | Viết các hàm thuần và giao diện `St` thu gọn (`290 × 43`) / mở rộng (`456 × 196`), timer `1000 ms`, seek, fallback ảnh bìa, `debugState()`, `destroy()` trong `extension/features/lockscreen.js` | ✅ | 1 file tự chứa, không `gi://` top-level, không Clipboard |
| **M5-T2** | Viết bộ unit test `tests/unit/lockscreen.test.mjs` kiểm tra hàm thuần, ngoại suy thời gian, vòng đời timer/signal, tương tác click/seek/control, privacy log, 20 vòng `create`/`destroy` | ✅ | `node --test tests/unit/lockscreen.test.mjs`: **9/9** đạt |
| **M5-T3** | Viết kịch bản headless `tests/headless/harness/lockscreenSteps.js` kiểm tra khoá/mở khoá, thu gọn/mở rộng, điều khiển/seek, timer `0` khi mở khoá/tạm dừng, `lockscreen-enabled`/`lockscreen-controls`, bật/tắt sạch | ✅ | **17/17** checks `lockscreen*` pass cả clean & `NUSA_USER_GTK=1` |
| **M5-T4** | Tích hợp & kiểm thử headless toàn cục Pha 2 (`tests/headless/run.sh`, `NUSA_USER_GTK=1`, `make test-install`, cập nhật số đo thực tế) | ✅ | **105/105** headless (clean & user GTK), **76/76** JS unit, **21/21** install, `0` rò rỉ |

## 6. Kết quả kiểm thử (Pha 2)

- **JS unit tests (`make test-js` — `node --test tests/unit`):** **`76/76` đạt** (`0` thất bại, gồm **9/9** test của `tests/unit/lockscreen.test.mjs`).
- **Scope check (`tools/feature-scope.sh lockscreen main`):** mã thoát `0`.
- **Headless integration (`tests/headless/run.sh` clean & `NUSA_USER_GTK=1`):** **`105/105` checks `ok`** trên cả 2 lượt (gồm toàn bộ **17/17** checks `lockscreen*`), **`0` `CRITICAL` / `JS ERROR` / `JS WARNING`**.
- **20 chu kỳ enable/disable (headless):** clean `enable->pinned` median `216.8 ms`, `disable->clean` median `34.1 ms`; user GTK median `215.4 ms` / `33.2 ms`; `afterDisable.leftovers.total = 0` (`0` actor/signal/timer rò rỉ).
- **Install sandbox (`make test-install`):** **`21/21` checks `ok`**, thoát `0`.
