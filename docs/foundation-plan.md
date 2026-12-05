# Kế hoạch Nền chung: khung để Mốc 2–5 làm song song

> Ngày lập: 2026-12-05. Đầu vào: `docs/decisions.md`, `docs/milestone-1-plan.md`, code Mốc 1, các màn mẫu trong `spikes/notch-window/extension/nook/views/`.
> Người nhận việc chưa biết gì về dự án thì làm **T0 trước**, không bỏ qua. Mọi việc khác giả định đã qua T0.
>
> **Trạng thái: đóng tạm 2026-12-06** (chủ dự án chốt). Code T1–T10 và tài liệu T11 đã xong; phần đo A/B trên phiên thật của T11 (`make install` + `make perf`) được hoãn để gộp đo sau khi hoàn thành Mốc 2 và Mốc 3. Mốc 2–4 đủ điều kiện chạy song song ngay.

## 1. Mục tiêu (Goal)

Sau mốc này, ba người (hoặc ba agent) làm **Mốc 2 Media, Mốc 3 Hệ thống/OSD, Mốc 4 Clipboard cùng lúc**, mỗi người trong thư mục của mình, merge vào `main` mà không xung đột và không phải sửa code chung. Mốc 5 Lock screen bắt đầu được khi Mốc 2 xong.

Cụ thể, mốc này dựng **khung rỗng nhưng chạy thật** cho những thứ mọi mốc sau đều cần:
- Giao thức chia theo feature (tiền tố `media.`, `system.`, `clip.`), mỗi feature một file riêng ở cả hai phía.
- Chỗ dành sẵn cho từng feature (module Rust, module extension, ô trên màn home, mục trong danh sách đăng ký), để không ai phải chèn dòng vào cùng một chỗ.
- `activity` chạy hết đường: Rust báo có nhạc/sự kiện → extension tự hiện dạng thu gọn (quyết định 10e), theo luật mới nhất thắng, hết thì trả về activity còn sống trước đó (Q3).
- Panel mở rộng chứa được widget GTK thật: nội dung từng màn, chuyển màn có cross-fade, thanh tab có icon.
- Feature `demo` (chỉ bản debug) để kiểm cả khung trong headless mà chưa cần dữ liệu thật.
- Script kiểm phạm vi: nhánh của feature nào chỉ được sửa file của feature đó.

## 2. Ngoài phạm vi

Dữ liệu thật (MPRIS, PipeWire, UPower, BlueZ, clipboard, SQLite), chặn OSD gốc của GNOME, lock screen và việc đổi `session-modes`, nội dung thật của các màn. Những thứ đó thuộc Mốc 2–5. Mốc này chỉ có dữ liệu giả của feature `demo`.

## 3. Điều kiện bắt đầu

| # | Điều kiện | Vì sao |
|---|---|---|
| B1 ✅ | Mốc 1 đóng tạm (2026-12-05, chủ dự án chốt): code T0–T8 xong, bộ đo T7 (`make perf`) có, `docs/perf-baseline.md` có số nền lần 2 (5/8 ngưỡng đạt). Việc kiểm còn treo ở §9 của `milestone-1-plan.md`, làm sau khi xong các mốc | T11 của mốc này A/B trong cùng phiên với bản không có khung (commit Mốc 1), nên không cần số nền đạt hết, chỉ cần bộ đo chạy được. Ngưỡng nào Mốc 1 đang hỏng thì T11 chỉ so chênh lệch, không đòi đạt tuyệt đối |
| B2 ✅ | Các câu hỏi ở §4 đã được chủ dự án chốt (2026-12-05) | Đổi sau khi Mốc 2–4 đã bắt đầu thì ba nhánh cùng phải sửa |

`tools/perf/` và `tests/tools/` là bộ đo của T7 Mốc 1, đã commit. Không đổi hành vi của chúng khi làm mốc này.

## 4. Các điểm phải chốt trước khi code

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| Q1 | Đặt tên tin của feature | ✅ Đã chốt (2026-12-05). **`<feature>.<tên>`**, ví dụ `media.state`, `system.osd`, `clip.add`. Tin Mốc 1 giữ nguyên tên (`hello`, `open`…), coi là feature `core`. `PROTO_VERSION` giữ 1: thêm tin là thay đổi cộng thêm, extension và binary luôn được cài cùng nhau (T8 Mốc 1). Chỉ tăng khi đổi nghĩa tin cũ | Nhìn tiền tố là biết chuyển cho ai, không cần bảng tra chung. Hai bên đã bỏ qua tin lạ và ghi log, nên tin mới không làm hỏng bản cũ |
| Q2 | Dịch vụ nền trong Rust chạy ở đâu | ✅ Đã chốt (2026-12-05). **Trên main loop GLib**, dùng `gio` (D-Bus proxy, file monitor, timeout) đã có trong cây phụ thuộc. Không tokio, không thread riêng. Việc chặn (SQLite ở Mốc 4) dùng `gio::spawn_blocking` rồi trả kết quả về main loop | `main.rs` đã đọc stdin trên main loop, không thread. Thêm runtime async thứ hai là thêm wakeup và thêm chỗ sai. Ngân sách: tiến trình Rust nhàn rỗi ≤ 0,5% CPU |
| Q3 | Ưu tiên ở dạng thu gọn | ✅ Đã chốt (2026-12-05). **Mới nhất luôn thắng, dạng ngăn xếp.** Activity có hai loại: **kéo dài** (nhạc đang phát, không hạn) và **ngắn** (OSD volume, có hạn giờ), nhưng không có thứ tự ưu tiên giữa feature hay giữa loại: activity bật **gần nhất** giữ dạng thu gọn. Nó tắt hoặc hết hạn thì trả về activity **còn sống** bật gần nhất trước đó (nhạc hiện lại sau OSD). Loại dài: chỉ chuyển từ tắt sang bật mới tính là "mới", gửi lại `on` khi đang bật không đổi thứ tự. Loại ngắn: mỗi lần `on` là một sự kiện mới, lên đầu và tính lại hạn (bấm âm lượng lần nữa thì OSD hiện lại, chốt ở T3). Hết mọi activity thì ẩn sau `hide-delay` (1 s), không ẩn ngay | Chủ dự án chọn "mới nhất thắng" thay cho thứ tự Media > Hệ thống > Clipboard. `hide-delay` tránh notch nháy khi chuyển bài (nhạc tắt rồi bật trong vài trăm ms) |
| Q4 | Thanh tab hiện tab nào | ✅ Đã chốt (2026-12-05). **Đủ 7 tab như video**, thứ tự cố định: Chính (`home`), Nhạc (`music`), Lịch (`calendar`), Khay (`tray`), Nhắc chữ (`prompter`), Trợ lý (`ai`), Lệnh (`files`). Tab có màn do feature đã đăng ký cấp thì bấm được; tab chưa có màn thì **mờ, không nhận bấm**. Bề rộng cố định 242 px (`TABBAR_WIDTH`). Tab `demo` (chỉ khi Q5 bật) nối thêm sau cùng, thanh tab rộng thêm một `TABBAR_ICON_STEP` | Giữ đúng bố cục video (quyết định 8). Lúc chốt, từ Mốc 2 tới Mốc 5 chỉ Chính và Nhạc có màn; Lịch, Khay, Nhắc chữ, Trợ lý, Lệnh chờ 6+ |
| Q5 | Feature `demo` có trong bản cài không | ✅ Đã chốt (2026-12-05). **Không.** Chỉ biên dịch khi `debug_assertions` và chỉ bật khi biến môi trường `NUSA_DEMO=1` | Bản cài (`make install`, release) không chứa đường điều khiển giả |

## 5. Cấu trúc đích

Chỉ liệt kê file mới hoặc đổi. File Mốc 1 không có ở đây thì giữ nguyên.

```
crates/nusa-island/src/
  protocol/mod.rs            parse_line: đọc `t`, tách tiền tố, chuyển cho core hoặc feature (T1)
  protocol/core.rs           tin Mốc 1, chuyển nguyên từ protocol.rs (T1)
  activity.rs                ActivityBoard: thuần, có test (T3)
  crossfade.rs               CrossFade<K>: cross-fade thuần giữa hai lớp, có test (T5)
  layout.rs                  Layer, vị trí lớp, hai vùng thu gọn, khung cắt khi đứng yên: thuần (T5)
  tabs.rs                    danh sách tab theo feature đã đăng ký, tab_for_view: thuần (T6)
  feature/mod.rs             FeatureId, trait Feature, danh sách đăng ký (T2)
  feature/host.rs            nối feature với Controller: tin vào/ra, activity, view (T2)
  feature/media/mod.rs       chỗ dành sẵn cho Mốc 2: rỗng, biên dịch được (T2)
  feature/system/mod.rs      chỗ dành sẵn cho Mốc 3 (T2)
  feature/clipboard/mod.rs   chỗ dành sẵn cho Mốc 4 (T2)
  feature/demo/              chỉ bản debug + NUSA_DEMO=1 (bản tối thiểu ở T5, đủ ở T9)
  notch/content.rs           widget của từng lớp: dựng lười, đặt chỗ, ẩn lớp ngoài cross-fade (T5)
  notch/stage.rs             chứa widget nội dung, cắt theo hình notch, vẽ cross-fade (T5)
  notch/tabbar.rs            thanh tab có icon, bấm để chuyển màn (T6)
  notch/home.rs              màn home chia 5 ô có chủ (T7)
extension/
  features/index.js          danh sách feature, đủ 4 dòng dành sẵn (T8)
  features/{media,system,clipboard,lockscreen}.js   stub rỗng (T8)
tests/unit/                  thêm test activity cho revealPolicy (T4), test router (T8)
tests/headless/harness/
  foundationSteps.js         kịch bản headless của mốc này (T9)
  {media,system,clipboard,lockscreen}Steps.js       stub, mỗi file export danh sách rỗng (T9)
tools/feature-scope.sh       kiểm nhánh feature chỉ sửa file của mình (T10)
tools/feature-scope.txt      bảng feature → đường dẫn được phép (T10)
docs/protocol.md             giao thức, chuyển từ milestone-1-plan §4, mỗi feature một mục (T1)
docs/adding-a-feature.md     hướng dẫn thêm feature, viết sau khi khung xong (T11)
```

Quy ước chia file theo feature: mỗi feature Rust có `mod.rs` (đăng ký), `protocol.rs` (tin vào/ra), `state.rs` (thuần, có test), `service.rs` (gio), `view.rs` (GTK). Mốc này chỉ tạo `mod.rs`; mốc sau tạo các file còn lại **trong thư mục của mình**.

## 6. Danh sách việc (thứ tự thực hiện)

Mỗi việc xong khi **lệnh kiểm** ở cột cuối chạy đạt. Mỗi việc một commit, tiêu đề `feat: Tn <mô tả>` (xem `git log`). Xong việc nào thì đánh ✅ vào bảng này và viết "Ghi chú Tn" ở §7 với số đo thật, như `milestone-1-plan.md` đã làm.

| # | Việc | Lệnh kiểm |
|---|---|---|
| T0 | **Khám phá dự án** (người mới, xem §7 Ghi chú T0): cài công cụ, đọc tài liệu theo thứ tự, chạy mọi bộ test, chạy notch trên Broadway và headless, trả lời 10 câu hỏi tự kiểm | `make test` đạt trên máy mình. `tools/snapshot-broadway.sh` ra ảnh. Trả lời đúng 10 câu, chủ dự án duyệt |
| T1 ✅ | Tách giao thức: `protocol.rs` → `protocol/{mod.rs,core.rs}`. `parse_line` đọc `t` trước, có dấu chấm thì chuyển cho parser của feature, không có thì cho `core`. `Inbound` có sẵn variant `Media`, `System`, `Clipboard` bọc enum **rỗng** của từng feature (chưa có tin nào). Chuyển §4 của `milestone-1-plan.md` sang `docs/protocol.md`, mỗi feature một mục trống sẵn, §4 cũ chỉ còn một dòng trỏ sang. Test trước: mọi test protocol Mốc 1 chạy **không sửa**; `media.x` → lỗi có nhắc feature `media`; `abc.x` (tiền tố lạ) → lỗi; `t` rỗng, `t` chỉ có dấu chấm → lỗi | `cargo test -p nusa-island protocol`, coverage `protocol/` ≥ 90% (`tools/coverage.sh`) |
| T2 ✅ | Khung feature Rust: `feature/mod.rs` (`FeatureId`, trait `Feature`, `registry()` trả đủ Media/System/Clipboard), `feature/host.rs` (nhận `Inbound` của feature → gọi đúng feature; gom tin ra; báo activity; gọi `set_visible` khi layer ẩn/hiện), 3 module dành sẵn là stub không làm gì. Hợp đồng ở §7 Ghi chú T2. `Controller` (`app.rs`) gọi host, không gọi thẳng feature nào | `cargo test`: test host với một feature giả trong test (nhận tin đúng feature, `set_visible(false)` tới mọi feature, feature lỗi không làm hỏng feature khác). `cargo clippy -- -D warnings` |
| T3 ✅ | `activity.rs`: `ActivityBoard` thuần theo luật Q3. Nhận `now_ms` từ ngoài, không tự đọc đồng hồ. Trả `(board mới, thay đổi)`: có/không activity, ai đang giữ dạng thu gọn, hạn gần nhất cần hẹn giờ. `Model` chỉ gửi `Outbound::Activity` **khi đổi**. `Controller` hẹn **một** `timeout_add_local_once` tới hạn gần nhất, không có loại ngắn thì không có timer nào | `cargo test activity`, coverage ≥ 95%. Có test: ngắn đè dài rồi trả lại; dài mới đè ngắn đang còn hạn, tắt dài mới thì ngắn còn hạn hiện lại; hai loại dài, mới hơn thắng, tắt thì trả cái cũ; gửi lại `on` khi đang bật không đổi thứ tự; activity giữa ngăn xếp tắt thì người giữ không đổi; gỡ khi không có; hết hạn đúng ms; không gửi `activity` lặp |
| T4 ✅ | Activity phía extension: `revealPolicy.js` thêm sự kiện `activity` và lý do `activity` (thêm `Activity` vào `RevealReason` bên Rust). Luật ở §7 Ghi chú T4. `session.js` chuyển tin `activity` vào `RevealController` (hiện đang bỏ qua ở nhánh `case 'activity'`) | `node --test tests/unit`: ≥ 8 test mới theo đúng các dòng luật ở Ghi chú T4, 13 test cũ không sửa |
| T5 ✅ | Nội dung trong panel: `Stage` chứa widget con. `notch/content.rs`: mỗi màn một `gtk::Fixed` đúng kích thước `View::size()`, dựng lười ở lần mở đầu, toạ độ tính từ mép trái thân panel (như spike). Chuyển màn: màn cũ mờ đi `CONTENT_FADE_OUT_S`, màn mới mờ vào `CONTENT_FADE_IN_S`, bắt đầu khi màn cũ đi được nửa đường (`metrics.rs`). Nội dung bị cắt theo hình notch đang co giãn, không lòi ra ngoài. `notch/collapsed.rs`: hai vùng trái/phải cho feature giữ activity, đổi chủ thì cross-fade. Màn không hiện thì không có widget trong cây vẽ và feature nhận `set_active(false)` | `tools/snapshot-broadway.sh` với kịch bản demo: ảnh dừng ở từng màn đúng vị trí, ảnh giữa chuyển động không có nội dung ngoài viền. Đứng yên 8 s: 0 khung (đếm như Ghi chú T6 Mốc 1) |
| T6 ✅ | Thanh tab: `tabs.rs` (thuần) giữ danh sách 7 tab cố định theo Q4, đánh dấu tab nào bấm được theo màn mà feature đã đăng ký cấp; `tab_for_view` (`music-output` thuộc tab `music`, như `tabbar.py` của spike). `notch/tabbar.rs` vẽ icon (icon và chữ tự chọn, không lấy của bản gốc), tab đang chọn là viên sáng có chữ, tab chưa có màn thì mờ. `Model::select(view)` là chuyển trạng thái mới, trả tin `state`. `tabbar_rect` và vùng nhận click tính theo bề rộng thật | `cargo test tabs model`: 7 tab đúng thứ tự, tab chưa có màn không bấm được. Headless: bấm tab demo → `state` đổi đúng `view`; bấm tab mờ → `state` không đổi; vùng click khớp thanh tab (242 px, thêm một bước khi có demo) |
| T7 ✅ | Màn home chia ô: `notch/home.rs` dựng 1050 × 146 với 4 vạch chia ở x = 224, 483, 654, 825 (đo từ video, xem `views/home.py`). Năm ô có chủ cố định: `Media` (Mốc 2), `Timer` (6+), `Mixer` (Mốc 3), `Meters` (Mốc 3), `Week` (6+). API `set_slot(slot, widget)`. Ô chưa có chủ để trống, vạch chia vẫn vẽ (giữ bố cục video, không co giãn lại) | Broadway: demo điền đủ 5 ô bằng khối màu → ảnh khớp toạ độ ô ±1 px; demo điền 1 ô → 4 ô còn lại trống |
| T8 ✅ | Khung feature extension: `extension/features/index.js` liệt kê sẵn 4 feature, mỗi feature một file stub theo hợp đồng ở §7 Ghi chú T8. `session.js` chuyển tin có tiền tố cho đúng feature, gọi `onClientReady()` khi tiến trình (re)start, `destroy()` theo thứ tự ngược lúc tạo. Lỗi trong một feature được bắt và ghi log, không làm hỏng feature khác hay session. Router tách ra hàm thuần để test bằng node | `node --test tests/unit` (router: đúng feature, tiền tố lạ → log, feature ném lỗi → các feature khác vẫn nhận tin). `tests/headless/run.sh`: bật/tắt 20 lần, 0 CRITICAL, không sót actor/signal/timer |
| T9 ✅ | Feature `demo` + kịch bản headless: Rust `feature/demo` (Q5) nhận `demo.activity {kind, on, ms}`, `demo.fill {slot}` và cấp một tab `demo`. Harness gửi tin qua `session.notchClient.send()`. `tests/headless/run.sh` đặt `NUSA_DEMO=1` cho gnome-shell (launcher của extension kế thừa môi trường). Thêm `foundationSteps.js` và 4 file step stub. Các check ở §7 Ghi chú T9 | `tests/headless/run.sh` hai lượt (sạch, và kèm `liquid-glass` + `hidetopbar` như Mốc 1): mọi check đạt. `cargo build --release` không chứa chuỗi `demo.activity` (`strings target/release/nusa-island \| grep -c demo.activity` = 0) |
| T10 ✅ | Kiểm phạm vi: `tools/feature-scope.txt` ghi feature → các đường dẫn được sửa; `tools/feature-scope.sh <feature> [base]` đọc `git diff --name-only base...HEAD`, **lỗi** khi sửa thư mục của feature khác hoặc file lõi, **cảnh báo** khi sửa file chung được phép (danh sách ở Ghi chú T10). Diễn tập: 3 nhánh tạm từ commit T9, mỗi nhánh thêm một tin + state giả trong thư mục của mình, merge cả 3 | Script: test bằng 3 diff mẫu (đúng phạm vi → 0; sửa feature khác → 1; sửa `model.rs` → 1). Diễn tập: merge 3 nhánh **0 xung đột**, `make test` đạt, xoá nhánh tạm |
| T11 ⏸ | Hiệu năng và tài liệu: đo A/B bằng bộ đo T7 Mốc 1, ghi vào `docs/perf-baseline.md` mục "Nền chung". Viết `docs/adding-a-feature.md` (các bước thêm feature, chỉ trỏ tới file thật). Cập nhật lộ trình trong `decisions.md`, trạng thái trong `README.md` | Tài liệu xong (`adding-a-feature.md`, `decisions.md`, `README.md`, `perf-baseline.md` §7). **Treo:** đo A/B phiên thật (`make install` + `make perf`) hoãn sau khi xong Mốc 2–3 theo chốt của chủ dự án (2026-12-06) |

## 7. Ghi chú từng việc

### Ghi chú T0: khám phá dự án

**Công cụ** (máy đích ở `decisions.md`: Ubuntu 26.04, GNOME Shell 50.1, Wayland):

| Công cụ | Kiểm |
|---|---|
| Rust stable, edition 2024 (lúc lập: rustc 1.100.1) | `rustc --version` |
| `cargo-llvm-cov` + `llvm-tools-preview` (T0 Mốc 1) | `cargo llvm-cov --version` |
| Node ≥ 22 cho `node --test` (lúc lập: v26.14) | `node --version` |
| GTK 4 dev, `gtk4-broadwayd`, `glib-compile-schemas` | `which gtk4-broadwayd glib-compile-schemas` |
| Python 3 + PyGObject (spike và `tools/`) | `python3 -c 'import gi'` |

Video tham khảo `docs/notchnook-pro-20261104.mp4` **không có trong repo** (`.gitignore`, clean-room). Xin chủ dự án. Chỉ dùng để đo bố cục và chuyển động; chữ, icon, ảnh và dữ liệu đều tự làm (quyết định 8).

**Đọc theo thứ tự**, mỗi bước ghi ra mình hiểu gì:
1. `README.md`: sản phẩm là gì, hai nửa (extension JS + tiến trình Rust).
2. `docs/decisions.md`: 12 quyết định, lộ trình, ngân sách hiệu năng, các spike S10–S14. Ngân sách là **hàng rào**: mốc nào vượt là chưa xong.
3. `spikes/notch-window/README.md`: cơ chế ghim cửa sổ và **danh sách bẫy**. Phần lớn lỗi khó của dự án đã nằm ở đây.
4. `docs/milestone-1-plan.md`: đọc kỹ các "Ghi chú Tn". Đó là chỗ ghi lỗi chỉ lộ ra trong gnome-shell thật.
5. Code Rust theo luồng dữ liệu: `main.rs` → `app.rs` (Controller: stdin → `Model` → stdout, cửa sổ) → `protocol.rs` → `model.rs` (thuần: mọi chuyển trạng thái trả `(Model mới, tin cần gửi)`, không sửa tại chỗ) → `notch/{window,stage,paint}.rs` (GTK) → `metrics.rs`, `shape.rs`, `motion.rs`.
6. Extension theo luồng: `extension.js` → `session.js` (tạo và gỡ mọi thành phần) → `clientProcess.js` → `notchLayer.js` → `revealPolicy.js` (thuần) → `revealController.js` → `visibility.js`, `edgeBarrier.js`, `panelClock.js`, `panelDock.js`, `glass.js`.
7. Test: `tests/unit/revealPolicy.test.mjs`, `tests/headless/run.sh` + `harness/`, `tests/install/run.sh`, `Makefile`.
8. Màn mẫu của spike `spikes/notch-window/extension/nook/views/` (Python): đây là **mẫu hành vi và toạ độ**, viết lại bằng Rust, không copy nguyên văn.

**Chạy** (không cài lên phiên thật ở bước này):
```
make test-rust && make test-js     # cargo test + clippy + node test
tests/headless/run.sh              # gnome-shell headless trong sandbox, không đụng phiên thật
tools/snapshot-broadway.sh         # notch trên Broadway, ảnh ở out/snapshots/
tools/coverage.sh                  # coverage gộp
```
`make install` chỉ chạy khi chủ dự án đồng ý: nó sửa `enabled-extensions` của phiên thật và cần đăng nhập lại. Không bao giờ đụng thư mục `nasu-island@…` (dự án cũ trên máy).

**10 câu tự kiểm** (chỗ có đáp án trong ngoặc):
1. Vì sao tiến trình Rust bắt buộc do extension spawn, không chạy bằng systemd? (quyết định 12, S10)
2. Ai quyết định notch hiện hay ẩn khi nhàn rỗi, Rust hay extension? Rust làm gì khi nhận `reveal`? (quyết định 10, `revealPolicy.js`, `Model::handle`)
3. Vì sao kính chỉ hiện khi đứng yên và fade theo 3 bậc chứ không theo khung? (quyết định 9, Ghi chú T6 Mốc 1)
4. Vì sao `Stage` vẽ một lớp trong suốt phủ cả surface ở mọi khung? (`paint::draw_clear_surface`, Ghi chú T4)
5. Người dùng tắt một extension khác thì extension mình bị gì, và test nào kiểm điều đó? (Ghi chú T4)
6. Vùng nhận click đổi lúc nào: theo hình đang vẽ hay hình đích? Vì sao? (S11, `Model::input_rects`)
7. Khi nào tiến trình Rust được phép có tick/timer chạy? (`Stage::start_ticking`, ngân sách "nhàn rỗi")
8. Vì sao lọc nút chuột bằng `global.get_pointer()` chứ không bằng `BarrierEvent.grabbed`? (Ghi chú T5)
9. Khoá máy thì extension làm gì, và Mốc 5 sẽ phải đổi gì? (`metadata.json` `session-modes`, Ghi chú T5)
10. Tiến trình notch crash thì ai khởi động lại, tối đa mấy lần, và trạng thái nào được gửi lại? (`clientProcess.js`, `session.js::_onReady`)

### Ghi chú T1: tách giao thức

Kết quả 2026-12-05: 90 test đạt (81 cũ + 9 mới ở `protocol/routing_tests.rs`), `protocol/tests.rs` của Mốc 1 không đổi một dòng. Coverage `protocol/core.rs` và `protocol/mod.rs` 100% dòng và region. Clippy `-D warnings` sạch. Headless 38/38 check, 0 CRITICAL / JS ERROR / JS WARNING.

- `parse_line` đọc dòng thành `serde_json::Value` một lần, lấy `t`: có dấu chấm thì `route()` chuyển cho `feature/<feature>/protocol.rs::parse(name, &value)`, không có thì `core::parse(value)`. Thiếu `t` hoặc `t` không phải chuỗi thì vẫn để serde của core báo lỗi, nên thông báo lỗi của Mốc 1 giữ nguyên.
- Lỗi mới `ProtocolError::UnknownMessage { feature, name }` cho tiền tố đúng mà tên lạ (`media.x`). Tiền tố lạ, `t` rỗng, `.x`, `media.` là `Invalid`. Tiền tố phân biệt hoa thường. Tên được chuyển nguyên phần sau dấu chấm đầu tiên (`media.a.b` → `a.b`).
- **Lệch kế hoạch:** `feature/mod.rs` và `feature/{media,system,clipboard}/{mod.rs,protocol.rs}` được tạo ngay ở T1 (§5 ghi T2), vì enum rỗng của từng feature phải nằm trong thư mục của feature đó thì Mốc 2–4 mới sửa được mà không đụng lõi. Mỗi feature có `PREFIX` trong `mod.rs`; T2 thêm phần đăng ký.
- `Model::handle` có ba nhánh `match *m {}` cho tin feature: enum còn rỗng nên không bao giờ chạy. T2 chuyển tin feature cho host trước khi tới `Model`.
- §4 của `milestone-1-plan.md` chuyển sang `docs/protocol.md` (mục core, media, system, clipboard, lockscreen). `decisions.md` quyết định 11 trỏ sang file mới.

### Ghi chú T2: hợp đồng feature phía Rust

Chốt trong code (2026-12-05): `crates/nusa-island/src/feature/mod.rs` (hợp đồng, có doc comment) và `feature/host.rs`. Tóm tắt:

```rust
pub enum FeatureId { Media, System, Clipboard }       // as_str() = tiền tố tin. Demo thêm ở T9

pub enum FeatureIn  { Media(MediaIn),  System(SystemIn),  Clipboard(ClipboardIn) }   // id()
pub enum FeatureOut { Media(MediaOut), System(SystemOut), Clipboard(ClipboardOut) }  // untagged, mỗi …Out tự mang `t`

pub trait Feature {                                    // mọi hàm trừ id() có mặc định rỗng
    fn id(&self) -> FeatureId;
    fn start(&self, ports: Ports);                     // một lần, sau `hello` (sau khi đã gửi `ready`)
    fn on_message(&self, msg: &FeatureIn);             // host chỉ đưa tin có id trùng
    fn set_visible(&self, on: bool);                   // layer ẩn/hiện: dừng/chạy lại animation, timer
    fn set_active(&self, target: ViewTarget, on: bool);// ViewTarget::{View(View), HomeSlot(HomeSlot), Collapsed}
    fn contributions(&self) -> Contributions;          // { views, home_slots, collapsed }, đọc một lần khi dựng
}

#[derive(Clone)]
pub struct Ports {                                     // host gắn sẵn id của feature vào mọi cổng
    pub send: Rc<dyn Fn(FeatureOut)>,                  // tin của feature khác bị bỏ, ghi log lỗi
    pub log: Rc<dyn Fn(LogLevel, String)>,             // ra journal, có tiền tố "<feature>: "
    pub activity: Rc<dyn Fn(ActivityUpdate)>,          // { on, kind: Long | Short { ms } } → T3
    pub select: Rc<dyn Fn(View)>,                      // xin đổi màn (B2 của Mốc 2) → Model::select
}
```

Khác so với bản đề xuất và lý do:
- **`on_message(&FeatureIn)` thay cho `&Self::In`.** Trait có kiểu liên kết thì không đặt chung vào `Vec<Rc<dyn Feature>>` được. Feature tự lấy variant của mình: `let FeatureIn::Media(m) = msg else { return };`. `Inbound` chỉ còn một variant `Feature(FeatureIn)` thay cho ba variant ở T1.
- **Thêm `log` và `select` vào `Ports`.** `select` là port đổi màn mà Mốc 2 cần (bấm ảnh bìa ở ô Media → màn nhạc). `Model::select`: đang mở rộng thì chuyển màn và gửi `state`; chưa mở rộng thì chỉ nhớ, lần mở sau vào thẳng màn đó (không tự mở, quyết định 10c).
- **`set_active` của host nhận chủ (`owner`) từ bên gọi.** Host giữ bảng `owner_of_view` / `owner_of_slot` từ `contributions`; chủ của vùng thu gọn là feature đang giữ activity, do T3/T5 biết.

Host: tin feature tới thẳng host, không qua `Model` (`Model::handle` bỏ qua `Inbound::Feature`). `hello` → `Model` trả `ready` → `host.start()` (chỉ lần đầu). `visible` → `Model` rồi `host.set_visible`. Feature **panic** thì host bắt (`catch_unwind`), ghi log lỗi, tắt hẳn feature đó (không gọi nữa, cổng của nó im). Hai feature trùng id hoặc cùng nhận một màn/ô: giữ cái đầu, ghi log lỗi. Cổng `activity` hiện chỉ ghi log `debug`, T3 nối vào `ActivityBoard`.

Kết quả 2026-12-05: 113 test đạt (14 test host với feature giả, 7 test `feature`, 3 test `Model::select`/tin feature). Coverage `feature/host.rs` 98,8% dòng; `feature/mod.rs` 83%, phần thiếu là 6 nhánh `id()` của enum còn rỗng, chạy được khi Mốc 2–4 thêm tin. Clippy `-D warnings` sạch, build release sạch. Headless 38/38, 0 CRITICAL / JS ERROR / JS WARNING.

Luật bắt buộc cho mọi feature:
- **Thuần trước, GTK sau.** Logic nằm trong `state.rs` dạng `fn apply(self, event) -> (Self, Vec<Effect>)`, có test, coverage ≥ 80%. `service.rs` và `view.rs` chỉ nối dây. Đây là cách `model.rs` Mốc 1 đã làm.
- **Không sửa tại chỗ.** State mới là bản sao (`Self { field, ..self }`), như `Model`.
- **Không thread, không runtime async thứ hai** (Q2).
- **Không timer khi không cần.** Lấy mẫu chỉ khi `set_active(true)`; `set_visible(false)` thì dừng hết. Không có nhạc thì sóng nhạc dừng hẳn (ngân sách ở `decisions.md`).
- Feature không import feature khác. Cần dữ liệu của nhau (Mốc 5 cần media) thì đi qua tin giao thức.

### Ghi chú T3: bảng activity

`crates/nusa-island/src/activity.rs`. `ActivityBoard` là mảng cố định, mỗi feature một ô `{ seq, expires_at }` (nên vẫn `Copy` và nằm trong `Model`). Người giữ dạng thu gọn = entry còn sống có `seq` lớn nhất. Mỗi feature giữ nhiều nhất một activity.

| Cập nhật | Kết quả |
|---|---|
| `off` | Bỏ entry của feature (không có thì không đổi gì) |
| Dài `on`, chưa có entry | Entry mới lên đầu, không hạn |
| Dài `on`, đã có (dài hoặc ngắn còn sống) | Giữ chỗ trong ngăn xếp, bỏ hạn |
| Ngắn `on` | Luôn lên đầu, hạn = `now + ms`. `ms = 0` thì bỏ ngay, không hẹn giờ |

- Mọi hàm nhận `now_ms` từ ngoài. `holder(now)` bỏ qua entry đã quá hạn dù chưa `expire`. `deadline()` là hạn sớm nhất, kể cả của loại ngắn đang bị che, để nó được dọn đúng lúc.
- `Model::activity` / `Model::expire_activity` gửi `Outbound::Activity` **chỉ khi có/không đổi**, so với lần đã báo gần nhất (`is_activity_reported`) chứ không so với bảng cũ. Nhờ vậy hẹn giờ tới trễ vẫn báo `off` đúng một lần. Đổi người giữ mà vẫn có activity thì không gửi gì: extension chỉ cần bật/tắt, người giữ là việc của T5. `hello` gửi lại `activity: true` sau `ready` nếu đang bật. Activity không tự hiện notch: extension quyết định (T4).
- Controller: cổng `activity` → `Model::activity(id, update, now_ms())` với `now_ms` từ `glib::monotonic_time()`, rồi hẹn lại **một** `timeout_add_local_once` tới `activity_deadline()`. Không có hạn thì gỡ timer, không hẹn gì.

Kết quả 2026-12-05: 135 test (17 test bảng, 5 test `Model`). Coverage `activity.rs` 100%, `model.rs` 98,6%. Clippy sạch, build release sạch, headless 38/38. Đường activity đầu-cuối (feature → extension → notch hiện) chưa chạy được trong gnome-shell vì chưa feature nào báo activity: kiểm ở T9 bằng feature `demo`.

### Ghi chú T4: luật activity phía extension

Trạng thái thêm `activity: false`. `shouldHideLater` thêm điều kiện `!state.activity`.

| Sự kiện | Kết quả |
|---|---|
| `activity on`, layer đang hiện, notch đang ẩn | Hiện với lý do `activity`. **Không** xét cooldown (cooldown chỉ để chống đẩy mép nhầm). Không hẹn giờ ẩn |
| `activity on`, notch đã hiện (do mép, thanh, hover) | Huỷ hẹn giờ ẩn, giữ nguyên lý do cũ |
| `activity on`, layer đang ẩn (overview, fullscreen) | Chỉ ghi nhận, không hiện |
| `activity off`, notch đang hiện, không hover, không mở rộng, thanh không hiện | Hẹn giờ ẩn `hide-delay`, không ẩn ngay (Q3) |
| `activity off` khi hover hoặc mở rộng | Không làm gì, luật cũ lo việc ẩn sau khi chuột rời |
| `visible on` khi `activity` đang bật | Hiện lại, lý do `panel` nếu thanh đang hiện, không thì `activity` |
| `clientRestarted` | `activity` về `false`. Rust gửi lại `activity` sau `ready` nếu còn |
| Đẩy mép khi đang hiện do activity | Không làm gì |
| Thanh `hidetopbar` thu lên khi có activity (thêm lúc làm T4) | Notch ở lại, tách khỏi thanh như khi đang hover. Hết activity thì về luật đếm giờ |
| Hẹn giờ ẩn tới khi có activity | Bỏ qua |

Kết quả 2026-12-05: `extension/revealPolicy.js` thêm sự kiện `activity` và trường `activity`; `shouldHideLater` thêm `!state.activity`; `revealController.activity(on)`; `session.js` chuyển tin `activity` vào đó. 13 test mới ở `tests/unit/revealActivity.test.mjs` (mỗi dòng bảng trên ít nhất một test), 13 test cũ ở `revealPolicy.test.mjs` không sửa: 26/26 đạt. Phía Rust thêm `RevealReason::Activity` (thiếu nó thì Rust bỏ dòng `reveal` có lý do `activity` như tin lỗi và notch không bao giờ hiện), có test; `docs/protocol.md` cập nhật. Headless 38/38, 0 CRITICAL / JS ERROR / JS WARNING. Đường đầu-cuối (feature báo → notch hiện trong gnome-shell) kiểm ở T9.

### Ghi chú T5: nội dung trong panel

Khác kế hoạch ở ba chỗ, đều để giữ phần thuần tách khỏi GTK:

- **Không có `notch/collapsed.rs`.** Hai vùng thu gọn là hàm thuần `layout::collapsed_regions` (hình vuông cạnh bằng chiều cao, sát hai mép thân; thân hẹp hơn hai lần chiều cao thì mỗi vùng một nửa). Đặt widget vào vùng nằm ở `notch/content.rs`.
- **Màn và dạng thu gọn là cùng một thứ: `layout::Layer`** (`View(View)` hoặc `Collapsed(FeatureId)`). Một `CrossFade<Layer>` (`crossfade.rs`) lo cả đổi màn, mở/thu gọn lẫn đổi người giữ activity. `Model::content_layer(now, has_collapsed)` chọn lớp: ẩn thì không có; mở rộng thì màn đang mở; thu gọn thì người giữ activity nếu nó có nội dung thu gọn, không thì notch trống.
- **Demo tối thiểu làm trước** (kế hoạch để ở T9) vì kiểm của T5 cần nội dung: `demo.activity {on, ms?}` (không có `ms` là loại dài) và `demo.show {view}` (`Ports::select`). Demo **mượn màn Calendar và Tray** thay vì có tab riêng. T9 cân nhắc lại: thêm tab `demo` và `demo.fill`, hoặc giữ cách mượn màn cho tới khi có tab thật.

Cách làm:

- `Stage` thành widget chứa: `size_allocate` đặt từng lớp đã dựng (`layout::layer_rect`; màn ở giữa mép trên đúng cỡ màn, dạng thu gọn theo **hình thu gọn** `Model::collapsed_outline()` chứ không theo hình đang co giãn, nên không phải cấp chỗ lại mỗi khung). `snapshot` vẽ: nền, nội dung, viền sáng, thanh tab. Viền sáng tách khỏi `draw_outline` thành `draw_rim` để nội dung không đè lên.
- Cắt: đang co giãn thì `push_fill` theo đường viền (cả tai); đứng yên thì `push_rounded_clip` theo thân (`layout::rest_clip`). Lớp đang mờ đi vẽ trước, lớp đích đè lên, mỗi lớp một `push_opacity`.
- Dựng lười qua `ContentHooks.build` (Controller → host → chủ màn hoặc người giữ activity), mỗi lớp một lần, kể cả khi trả `None` (màn home trước T7 trống). Hook gọi ngoài mọi `borrow` vì feature có thể gọi ngược `Ports::select` lúc dựng.
- Lớp ngoài `CrossFade::members()` thì `set_child_visible(false)` (không vẽ, không nhận chuột). Vào/ra danh sách đó thì `ContentHooks.on_active` → `host.set_active(chủ, ViewTarget, on)`; lớp ra báo trước lớp vào (`layout::member_changes`). Layer ẩn (`visible off`) thì `finish()`: không còn lớp nào, mọi feature nhận `set_active(false)`.
- Công cụ: `NUSA_SCENARIO=demo tools/snapshot-broadway.sh` chạy kịch bản demo; `NUSA_SNAPSHOT_FRAMES=1` chụp thêm từng khung đang chuyển động (`NNN-frame-<mode>.png`). Kịch bản mặc định (`core`) không đổi.

Kết quả 2026-12-06:

| Kiểm | Kết quả |
|---|---|
| Test Rust | 167 đạt (thêm 6 `layout`, 4 `model::content`, 10 `crossfade`, demo). Coverage `crossfade.rs` 100 %, `layout.rs` 100 %, `model.rs` 98 % |
| `clippy -D warnings` debug và release | Sạch. Bản release không có chuỗi `demo.activity` |
| Broadway demo, ảnh dừng | Thu gọn có activity: chấm cam trái, ô xanh lá phải; viên nang 300×32: hai phần theo hai đầu; calendar/tray: khối góc đúng chỗ, góc dưới bị bo cắt; tắt activity và hết hạn activity ngắn (600 ms): notch trống |
| Broadway demo, 17 khung thu gọn → calendar | Phần thu gọn mờ đi trước, calendar hiện từ nửa đường, bị cắt theo hình đang lớn; không có gì ngoài viền. Khối ở góc trên chỉ lộ trong tai (vẫn trong hình) khi thân còn hẹp hơn màn |
| Đứng yên 8 s (Broadway, mở calendar có nội dung) | 0 khung: sau ảnh dừng cuối không có khung nào |
| Kịch bản `core` (Mốc 1) so với bản trước T5 | 6/6 ảnh giống từng pixel, stdout giống hệt |
| Headless (`make test`) | Lượt 1: 37/38, trượt `glassCpuWithinOnePoint` (3,50 so với 2,33; CPU đo theo bậc thô 2,33 / 3 / 3,5, T5 không đụng extension và kính). Lượt 2: 38/38 (3,14 so với 3,52). `glassCpuAtRest` 0 khung trong 8 s ở lượt 1; lượt 2 có 1 khung ở khối không kính, ngoài ngưỡng của check |

Chưa đo: CPU của cắt theo đường viền với nội dung thật trong gnome-shell (rủi ro ở §9). Headless chưa có nội dung (màn home trống, demo chưa chạy trong headless), nên đo khi T9 đưa demo vào headless và T11 đo A/B.

### Ghi chú T6: thanh tab

- `crates/nusa-island/src/tabs.rs`: `TabId` và `TabBar` thuần, giữ `Copy` qua bitmask 7 tab cố định (`FIXED`: Chính, Nhạc, Lịch, Khay, Nhắc chữ, Trợ lý, Lệnh) cộng cờ `has_demo` (`#[cfg(debug_assertions)]`). `Home` luôn bấm được; các tab khác bật theo `host.owned_views()`. Bề rộng giữ đúng `242` px và thêm `26,5` px khi có `View::Demo` (`268,5` px). `Model::click_at(x, y)` mở rộng khi thu gọn và gọi `TabBar::hit_test` → `Model::select` khi đang mở rộng; `Model::input_rects()` dùng `self.tabs.rect(&target)`.
- `crates/nusa-island/src/notch/tabbar.rs`: vẽ trực tiếp bằng GSK + Pango (viên nang nền tối, viên sáng tab đang chọn, 7/8 icon hình học tự vẽ + nhãn chữ bằng Pango) để không phụ thuộc icon theme hệ thống và không bị CSS theme (MacTahoe) ghi đè.
- `View::Demo` (`500 × 220`, `#[cfg(debug_assertions)]`) thay cho việc demo mượn màn `Calendar`/`Tray` ở T5, giúp giữ đủ 6 tab chưa có feature thật ở trạng thái mờ theo Q4.

Kết quả 2026-12-06:

| Kiểm | Kết quả |
|---|---|
| Test Rust | 175 đạt (debug) / 166 đạt (release); thêm 6 test `tabs` và 2 test `model`. Coverage `tabs.rs`: 96,7% dòng / 95,9% region; `model.rs`: 95,6% dòng |
| `clippy -D warnings` debug và release | Sạch, build release sạch |
| Broadway (`core` và `demo`) | Thanh tab 7 icon (Chính là viên sáng) ở `core`; 8 icon (thêm Demo ở cuối) ở `demo`, đứng yên 8 s: 0 khung |
| Headless (không `NUSA_DEMO`) | 40/40 check đạt (`tabbarClickRegionMatchesWidth` 242 px, `dimmedTabDoesNotSwitch`), 0 CRITICAL / JS ERROR / JS WARNING |
| Headless (`NUSA_DEMO=1`) | 42/42 check đạt (vùng click 268,5 px, bấm tab mờ không đổi, bấm tab `Demo` → `view = demo`, bấm `Chính` → `view = home`), 0 CRITICAL / JS ERROR / JS WARNING |

### Ghi chú T7: màn home chia 5 ô

- `crates/nusa-island/src/layout.rs`: thêm hằng `HOME_DIVIDERS_X = [224, 483, 654, 825]`, `HOME_DIVIDER_TOP = 35`, `HOME_DIVIDER_BOTTOM = 138` và hàm thuần `home_slot_rect(HomeSlot)` chia gọn 5 ô không đè lên 4 vạch 1 px (`Media` 0..224, `Timer` 225..483, `Mixer` 484..654, `Meters` 655..825, `Week` 826..1050; tổng 224+1+258+1+170+1+170+1+224 = 1050).
- `crates/nusa-island/src/notch/home.rs`: `HomeView` bọc `gtk::Fixed` `1050 × 146` với lớp nền `DrawingArea` (`can_target = false`) vẽ 4 vạch dọc `rgba(1, 1, 1, 0.10)` miễn nhiễm CSS theme và API `set_slot(slot, Option<gtk::Widget>)`.
- `Feature::build_home_slot` + `Host::build_home_slot` + `Host::set_home_active`: màn `Home` tự dựng lười và nạp ô từ feature sở hữu ô đó; khi màn `Home` vào/ra cross-fade, host gọi `set_active(owner, ViewTarget::HomeSlot(slot), on)` cho từng chủ ô. `Ports` giữ nguyên 4 trường (Ghi chú T2); `demo.fill {slot, on?}` nối riêng ở bản debug qua `registry_with_demo` và khôi phục widget của chủ thật khi `on: false`.

Kết quả 2026-12-06:

| Kiểm | Kết quả |
|---|---|
| Test Rust | 179 đạt (debug) / 168 đạt (release); thêm test `layout::home_slots`, `host::build_home_slot` + `set_home_active`, `demo.fill` |
| `clippy -D warnings` debug và release | Sạch |
| Broadway (`NUSA_SCENARIO=home`) | 5 ô màu khớp đúng toạ độ từng pixel (`25..249`, `250..508`, `509..679`, `680..850`, `851..1075`), 4 vạch chia đúng `x = 249, 508, 679, 850`; khi chỉ điền ô `media`, 4 ô còn lại đen trống và đủ 4 vạch chia |

### Ghi chú T8: hợp đồng feature phía extension

```js
// extension/features/media.js (stub ở mốc này)
export const PREFIX = 'media';
/** @returns {{onMessage(msg): void, onClientReady(): void, destroy(): void}} */
export function create({send, log, settings}) { ... }
```

- `index.js` có đúng 4 dòng import dành sẵn (`media`, `system`, `clipboard`, `lockscreen`). Mốc sau **không sửa** `index.js`, chỉ viết vào file của mình.
- `lockscreen` không có tin riêng ở Rust: nó đọc tin `media.*` mà session chuyển tiếp cho cả `media` và `lockscreen`. Cách chuyển tiếp chốt ở Mốc 5; mốc này chỉ để chỗ.
- Mọi signal, timer, actor tạo trong `create` phải gỡ trong `destroy`. Kiểm bằng vòng bật/tắt 20 lần của headless.
- Feature nào đọc dữ liệu nhạy cảm (clipboard) phải tự dừng khi `Main.sessionMode.isLocked`. Hiện extension bị tắt lúc khoá máy (`session-modes: ["user"]`), nhưng Mốc 5 sẽ đổi điều đó; viết đúng từ đầu để Mốc 5 không phải sửa Mốc 4.
- Khoá GSettings của feature đặt tên `<feature>-<tên>` và nằm trong khối có comment của feature trong file schema. T8 tạo sẵn 4 khối rỗng cách nhau, để các nhánh thêm khoá không đè lên nhau.

Kết quả 2026-12-06: `extension/featureRouter.js` (thuần, hỗ trợ `WATCHES` để chuyển tiếp `media.*` cho cả `media` và `lockscreen`, bắt lỗi từng feature trong `create`/`onMessage`/`onClientReady`/`destroy`, `destroy` ngược thứ tự tạo), `extension/features/{index,media,system,clipboard,lockscreen}.js`, nối vào `extension.js` và `session.js` (thêm `session.feature(prefix)`), 4 khối GSettings ngăn cách tĩnh ≥ 6 dòng trong schema, cập nhật `tools/install/{common,install,uninstall}.sh` (gồm xoá `~/.cache/nusa-island` khi gỡ) và `tests/install/run.sh`.
- `make test-js`: 29/29 đạt (thêm 3 test router ở `tests/unit/featureRouter.test.mjs`).
- `tests/install/run.sh`: 21/21 đạt (bản cài đủ mọi module con `features/*.js` và nạp sạch trong gnome-shell headless).
- `tests/headless/run.sh`: 40/40 check đạt, 20 vòng bật/tắt (enable→pinned trung vị 192,3 ms, disable→clean trung vị 31,2 ms), 0 CRITICAL / JS ERROR / JS WARNING, 0 actor/signal/timer/process sót.

### Ghi chú T9: các check headless

| Check | Đạt khi |
|---|---|
| Activity dài bật khi notch ẩn | Notch hiện dạng thu gọn mà không cần đẩy mép, vùng trái/phải có nội dung demo |
| Activity dài tắt | Ẩn sau `hide-delay` ±50 ms |
| Activity ngắn 1500 ms đè activity dài | Nội dung thu gọn đổi sang loại ngắn, hết hạn thì trả lại loại dài, notch không ẩn giữa chừng |
| Activity khi fullscreen | Không hiện. Thoát fullscreen thì hiện |
| Activity khi đang trong cooldown sau đẩy mép | Vẫn hiện |
| Bấm tab demo / tab Home | `state.view` đúng, cross-fade xong trong `CONTENT_FADE_OUT_S` + `CONTENT_FADE_IN_S` (+1 khung) |
| `demo.fill` cả 5 ô | Đủ 5 khối ở đúng toạ độ ô |
| `kill -9` tiến trình khi activity đang bật | Respawn, notch hiện lại dạng thu gọn trong ≤ 2 s |
| Bật/tắt 20 lần với demo chạy | 0 CRITICAL / JS ERROR / JS WARNING, không sót actor, signal, timer, tiến trình |
| Không có `NUSA_DEMO` | Không có tab demo, `demo.*` bị bỏ qua và ghi log |

Kết quả 2026-12-06: thêm chủ activity ngắn `DemoShort` (`#[cfg(debug_assertions)]`, khối xanh dương + chấm vàng) tách ô với `Demo` (cam + xanh lá) để kiểm thật luật ngắn đè dài trên `ActivityBoard`, nhận `demo.activity {kind?: "long"|"short", on, ms?}`; thêm `foundationSteps.js` + 4 stub `{media,system,clipboard,lockscreen}Steps.js` (mỗi file `export const steps = []`), `tests/headless/run.sh` mặc định đặt `NUSA_DEMO=1`.
- Lượt 1 (sạch, `NUSA_DEMO=1`, 20 vòng): **50/50** check đạt, hiện activity 5,2 ms, ẩn sau `hide-delay` 1000,5 ms, hiện trong cooldown 20,9 ms, respawn sau `kill -9` 1387,5 ms, kính A/B 4,47% so với 4,16% (+0,31 điểm), 0 CRITICAL / JS ERROR / JS WARNING.
- Lượt 2 (MacTahoe + 6 extension người dùng gồm `liquid-glass` + `hidetopbar`, `NUSA_DEMO=1`, 20 vòng): **45/45** check đạt, hiện activity 5,2 ms, ẩn sau `hide-delay` 1002,2 ms, hiện trong cooldown 17,8 ms, respawn sau `kill -9` 1411,8 ms, kính A/B 7,99% so với 7,02% (+0,97 điểm), 0 CRITICAL / JS ERROR / JS WARNING.
- Lượt không có `NUSA_DEMO` (`NUSA_DEMO=0`): **41/41** check đạt (`noDemoTabbarWidth242`, `demoMessagesIgnoredWithoutEnv`), `shell.log` có dòng `no feature demo for message, dropped`.
- Bản release: `strings target/release/nusa-island | grep -c demo.activity` = `0`, `demo-short` = `0`.

### Ghi chú T10: phạm vi feature

| Feature | Được sửa |
|---|---|
| `media` | `crates/nusa-island/src/feature/media/**`, `extension/features/media.js`, `tests/unit/media*`, `tests/headless/harness/mediaSteps.js`, `docs/milestone-2-plan.md` |
| `system` | như trên với `system`, `docs/milestone-3-plan.md` |
| `clipboard` | như trên với `clipboard`, `docs/milestone-4-plan.md` |
| `lockscreen` | `extension/features/lockscreen.js`, `tests/unit/lockscreen*`, `tests/headless/harness/lockscreenSteps.js`, `docs/milestone-5-plan.md` |
| **File chung (chỉ cảnh báo)** | `Cargo.toml`, `Cargo.lock`, `docs/protocol.md` (chỉ mục của mình), khối của mình trong file schema, `docs/decisions.md` |

Mọi file khác (`model.rs`, `app.rs`, `protocol/mod.rs`, `session.js`, `notch/**`…) là **lõi**: nhánh feature sửa vào là lỗi. Cần sửa lõi thì làm một nhánh riêng, merge trước, rồi các nhánh feature rebase. `Cargo.lock` xung đột thì không sửa tay: lấy bản của `main` rồi chạy `cargo build` để sinh lại.

Kết quả 2026-12-06:
- `tools/feature-scope.txt` + `tools/feature-scope.sh` (hỗ trợ cả `tests/headless/harness/<feature>*`, chốt luôn B3 của `docs/milestone-2-plan.md`). `tests/tools/test_feature_scope.py`: 5 test mới (tổng 24/24 `make test-tools` đạt).
- **Lỗ hổng khung bắt được khi diễn tập (§9):** `feature/mod.rs::registry()` trước đó khởi tạo unit struct `Rc::new(media::Media)` khiến feature có state không thêm được trường mà không sửa lõi `feature/mod.rs`. Đã đổi sang `Media::new()` / `System::new()` / `Clipboard::new()` ngay trong T10.
- Tách sẵn các mục con trong `docs/protocol.md` (cách nhau ≥ 6 dòng tĩnh) và các khối comment trong `.gschema.xml`.
- Diễn tập 3 nhánh `tmp/rehearsal-{media,system,clipboard}` (mỗi nhánh thêm tin `ping`/`pong`, `state.rs` thuần, dùng đủ 4 cổng `Ports`, xử lý phía extension, thêm test JS, ghi `docs/protocol.md` và thêm khoá GSettings): cả 3 nhánh qua `tools/feature-scope.sh` với 0 lỗi; merge vào `tmp/rehearsal-merge` **0 xung đột**; `cargo test`, `clippy -D warnings`, `make test-js`, `make test-tools`, `glib-compile-schemas --strict --dry-run` đều đạt; đã xoá sạch các nhánh tạm.
- Coverage (`tools/coverage.sh`): toàn crate **86,9% dòng / 85,0% region** (≥ 80%); `protocol/` **100%**, `activity.rs` **100%**, `tabs.rs` **98,7% dòng / 98,0% region** (đều ≥ 90%). `tests/install/run.sh`: 21/21 đạt.

### Ghi chú T11: tài liệu và hoãn đo hiệu năng phiên thật

Kết quả 2026-12-06:
- Đã viết [`docs/adding-a-feature.md`](adding-a-feature.md) hướng dẫn đầy đủ từng bước (kèm ví dụ `media.ping` → `media.pong` khớp 100% với code đã diễn tập ở T10).
- Đã cập nhật lộ trình ở [`docs/decisions.md`](decisions.md), trạng thái ở [`README.md`](../README.md), ghi nhận số đo headless và quyết định hoãn đo phiên thật ở [`docs/perf-baseline.md`](perf-baseline.md) §7.
- Chủ dự án chốt hoãn phần `make install` + `make perf` trên phiên thật sang sau khi hoàn thành Mốc 2 và Mốc 3.

## 8. Tiêu chí đạt mốc

Mốc xong khi **tất cả** dòng dưới đúng:

1. T0–T11 đều ✅ trong bảng §6, mỗi việc có "Ghi chú Tn" với số đo thật.
2. `make test` đạt trên máy chủ dự án: cargo test, clippy `-D warnings`, node test, headless hai lượt, kịch bản cài đặt.
3. Coverage (`tools/coverage.sh`): ≥ 80% toàn crate, ≥ 90% cho `protocol/`, `activity.rs`, `tabs.rs`.
4. Ngân sách hiệu năng ở `decisions.md` vẫn đạt khi chạy bản release không demo, A/B với nền Mốc 1 trong cùng phiên (T11).
5. Diễn tập song song (T10): 3 nhánh feature merge 0 xung đột.
6. `docs/adding-a-feature.md` được một người không viết khung dùng để thêm tin `media.ping` từ đầu đến cuối mà không phải hỏi.
7. Bản cài thật (`make install`, đăng nhập lại) hành xử **y như Mốc 1**: không notch tự hiện, không tab `demo`, đồng hồ và ghép thanh như cũ. Khác biệt duy nhất được phép: thanh tab có 7 icon theo Q4, chỉ Chính bấm được.

## 9. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Thêm widget GTK vào panel làm rớt khung khi mở/đóng, nhất là ở 144 Hz | Dựng lười, chỉ màn đang hiện nằm trong cây vẽ. T11 đo 20 chu kỳ mở/đóng có home đầy ô demo |
| Cắt nội dung theo hình notch mỗi khung tốn CPU | Chỉ cắt khi đang chuyển động; đứng yên thì cắt bằng hình chữ nhật (làm ở T5). Đo khi demo chạy trong headless (T9, T11), xem Ghi chú T5 |
| OSD ở Mốc 3 cần dạng thu gọn rộng hơn 232 px | Ngoài phạm vi. `Outline::collapsed()` hiện cố định; Mốc 3 sửa lõi bằng nhánh riêng theo Ghi chú T10 |
| Nội dung clipboard dài hơn `MAX_LINE_BYTES` (64 KiB) | Ngoài phạm vi. Mốc 4 chốt cắt ngắn hay chuyển qua file; không nâng giới hạn chung khi chưa có lý do |
| Mốc 5 đổi `session-modes` làm mọi feature extension chạy cả lúc khoá máy | Luật `isLocked` ở Ghi chú T8 áp dụng từ bây giờ |
| Người làm feature sửa lõi "cho nhanh" | `tools/feature-scope.sh` chạy trước mỗi lần merge, lỗi thì không merge |
| Chữ ký trait ở Ghi chú T2 không đủ cho một feature thật | Diễn tập T10 dùng một tin + state thật sự đi qua `Ports`. Thiếu thì sửa khung trong mốc này, trước khi Mốc 2–4 bắt đầu |

## 10. Sau mốc này

Mỗi mốc 2, 3, 4 viết kế hoạch riêng (`docs/milestone-N-plan.md`) theo khuôn này: bắt đầu bằng phạm vi file (Ghi chú T10), các tin giao thức thêm vào mục của mình trong `docs/protocol.md`, rồi danh sách T có lệnh kiểm. Làm mỗi mốc trong một worktree riêng, nhánh `m2-media`, `m3-system`, `m4-clipboard`. Mốc 5 bắt đầu khi Mốc 2 đã merge.
