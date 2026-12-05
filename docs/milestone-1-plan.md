# Kế hoạch Mốc 1: khung vỏ notch (Rust + extension)

> Ngày lập: 2026-12-05. Đầu vào: `docs/decisions.md`, `spikes/notch-window/README.md` (cơ chế, bẫy, số đo phiên thật).
> Spike là **mẫu hành vi**, không copy nguyên văn: code sản phẩm viết lại bằng Rust, extension viết lại gọn theo cấu trúc dưới đây.
>
> **Trạng thái: đóng tạm 2026-12-05** (chủ dự án chốt). Code của T0–T8 đã xong và chạy trên phiên thật. Các việc kiểm còn treo ghi ở [§9](#9-việc-còn-treo-khi-đóng-tạm), làm sau khi hoàn thành toàn bộ các mốc.

## 1. Mục tiêu (Goal)

Một notch chạy được hằng ngày trên phiên thật: ghim ở giữa mép trên màn hình chính, dời đồng hồ sang phải, **ẩn hẳn khi nhàn rỗi và chỉ hiện khi đẩy chuột vào mép trên** (quyết định 10), mở rộng bằng click/phím tắt, ẩn khi overview/fullscreen/khoá máy, ghép vào top bar khi `hidetopbar` hiện thanh. Vùng mở rộng **chỉ có khung + thanh tab rỗng**, chưa có widget. Cài/gỡ/sao lưu bằng `make`.

## 2. Ngoài phạm vi

Media, OSD, clipboard, lock screen (Mốc 2–5). Nội dung các màn trong video (giữ ở spike, port dần theo mốc). Lớp kính: **có** trong Mốc 1 nhưng theo ràng buộc S12 (chỉ hiện khi đứng yên).

## 3. Các điểm phải chốt trước khi code

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| P1 | Kênh extension ↔ tiến trình Rust | ✅ Đã chốt (quyết định 11). **Giữ pipe stdin/stdout, đổi sang JSON từng dòng.** D-Bus chỉ dùng cho điều khiển từ ngoài (CLI debug), thêm sau nếu cần | Tiến trình **bắt buộc** do extension spawn (S10: chỉ `Meta.WaylandClient` mới nhận diện được cửa sổ), nên pipe luôn có sẵn, riêng tư (tiến trình khác không ghi vào được), sống chết theo tiến trình, không cần tên bus, không lo giả mạo. D-Bus session thì mọi tiến trình của user đều gọi được, phải kiểm PID chủ tên |
| P2 | systemd `--user` (tài liệu 02 §6.3) | ✅ Đã chốt (quyết định 12). **Bỏ.** Extension spawn và respawn (đã có trong spike, giới hạn số lần) | Cửa sổ do systemd chạy thì extension không nhận diện được. Ghi đè §6.3 của tài liệu 02 |
| P3 | Nơi đặt binary | ✅ Đã chốt (2026-12-05). `~/.local/libexec/nusa-island/nusa-island`; extension đọc đường dẫn từ khoá GSettings `client-path` (mặc định đường dẫn trên) | Tránh nhầm với lệnh người dùng trong `~/.local/bin`; đổi được khi phát triển (`cargo run`) |
| P4 | UUID extension sản phẩm | ✅ Đã chốt (2026-12-05). `nusa-island@nhatnam201104.github.io` | Khác UUID spike để chạy song song khi so sánh. Lưu ý: trên máy còn thư mục `nasu-island@…` (dự án cũ, chưa bật), không đụng |

## 4. Giao thức (P1, quyết định 11)

Mỗi dòng một object JSON, có trường `"t"` (type). Bên nhận bỏ qua và ghi log dòng không hợp lệ, không crash.

**Extension → Rust (stdin)**

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `hello` | `proto: 1`, `monitor: {w,h,scale}` (không có tần số quét: Mutter 18 không cho JS đọc; Rust lấy từ `gdk::Monitor` nếu cần) | Gửi ngay sau spawn. Rust trả `ready` |
| `open` / `close` / `toggle` | `reason: "hover"\|"click"\|"key"` | Lệnh mở/đóng |
| `dock` | `w`, `h` hoặc `null` | Ghép vào thanh (viên nang) hoặc về dạng dính mép |
| `visible` | `on: bool` | Layer bị ẩn (overview/fullscreen): Rust về `hidden` ngay, **dừng mọi animation/timer**. Hiện lại thì vẫn ẩn, chờ `reveal` |
| `reveal` | `on: bool`, `reason: "edge"\|"panel"\|"key"` | Extension quyết định hiện/ẩn dạng thu gọn theo quyết định 10 (rào áp lực, chuột rời 1 s). Rust chỉ vẽ, không tự đoán hover |

**Rust → extension (stdout)**

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `ready` | `proto: 1`, `version` | Bắt tay xong |
| `state` | `expanded: bool`, `view` | Đổi trạng thái (cho log và phép đo) |
| `activity` | `on: bool` | Có/không có nhạc hoặc sự kiện cần hiện dạng thu gọn (từ Mốc 2) |
| `hover` | `on: bool` | Con trỏ vào/rời vùng nhận click của notch. Chỉ gửi khi đổi; về `hidden` thì tự gửi `false`. Extension dùng để đếm giờ ẩn (quyết định 10d) |
| `glass` | `rect: [x,y,w,h,r]` hoặc `null` | Chỉ gửi khi panel **đã đứng yên** (S12) |
| `log` | `level`, `msg` | Log về journal của shell (stderr vẫn có) |

## 5. Cấu trúc repo đích

```
Cargo.toml                    workspace
crates/nusa-island/           binary GTK (gtk4 0.11 feature gnome_50, libadwaita 0.9)
  src/main.rs                 khởi tạo app, đọc stdin trên GLib main loop (không thread)
  src/protocol.rs             parse/serialize JSON từng dòng (serde), test đơn vị
  src/{metrics,motion,shape}.rs   số đo, chuyển động, hình dạng: thuần dữ liệu, không GTK (T2)
  src/notch/{window,stage,region}.rs   phần GTK (T3)
extension/                    nusa-island@nhatnam201104.github.io
  metadata.json  extension.js  session.js  clientProcess.js  notchLayer.js  visibility.js
  revealPolicy.js (luật thuần, test bằng node)  revealController.js  edgeBarrier.js
  panelClock.js  panelDock.js  glass.js  schemas/
tests/unit/                   node --test cho phần JS thuần (revealPolicy)
tools/measure-live.py         (chuyển từ spike) + tools/frame-report.js (xem T7)
tests/headless/               kịch bản gnome-shell --headless (chuyển từ spike scenario.js)
Makefile
```

## 6. Danh sách việc (thứ tự thực hiện)

Mỗi việc xong khi **lệnh kiểm** ở cột cuối chạy đạt.

| # | Việc | Lệnh kiểm |
|---|---|---|
| T0 ✅ | Cài công cụ: `rustup component add llvm-tools-preview && cargo install cargo-llvm-cov` | `cargo llvm-cov --version` |
| T1 ✅ | Workspace Rust + `protocol.rs` (test trước: parse mọi `t`, dòng lỗi, trường thiếu) | `cargo test -p nusa-island protocol` |
| T2 ✅ | `motion.rs` (thay spring của spike: ease-out đo từ video, xem dưới), `shape.rs` (đường viền notch + tai lõm, viên nang, gradient, dải kính), `metrics.rs`, test hình học và test bám đường cong video | `cargo test`, coverage ≥ 80% cho 3 module (đạt: metrics 100%, motion 98%, shape 100%) |
| T3 ✅ | Cửa sổ trong suốt + `Stage` vẽ khung và thanh tab rỗng, input region theo hình đích (`gdk::Surface::set_input_region`), CSS ở mức trên `STYLE_PROVIDER_PRIORITY_USER`, bỏ class `background`. Logic trạng thái tách ra `model.rs` (thuần, có test): ẩn/thu gọn/mở rộng/viên nang, `glass` chỉ gửi khi đứng yên. Viên nang bo đủ 4 góc (`top_radius`, spike để vuông góc trên) | `tools/snapshot-broadway.sh`: chạy trên Broadway với theme người dùng, ảnh nền alpha = 0, chuỗi `state`/`glass` đúng. **Còn:** xem bằng mắt trong nested shell (vận tốc khi đổi đích giữa chừng) |
| T4 ✅ | Extension: `clientProcess.js` (spawn `Meta.WaylandClient`, respawn có giới hạn, pipe JSON), `notchLayer.js` (layer trên `panelBox`, nhận actor ở `window-created`), teardown theo các bẫy trong README spike | Kịch bản headless: 0 CRITICAL, bật/tắt 20 lần không sót actor. `tests/headless/run.sh`, xem ghi chú T4 |
| T5 ✅ | `visibility.js` (overview, fullscreen, khoá máy → gửi `visible`; **quyết định 10**: ẩn khi nhàn rỗi, hiện qua rào áp lực, bỏ qua khi giữ nút chuột/fullscreen/overview, thời gian chờ ẩn và cooldown; trả lời S14), `panelClock.js` (dời/trả `dateMenu`), `panelDock.js` (ghép thanh khi `hidetopbar` hiện, sửa lỗi spike: panel mở rộng phải dời theo thanh) | Kịch bản headless hai lượt: sạch và kèm `liquid-glass` + `hidetopbar`. Xem ghi chú T5 |
| T6 ✅ | Kính: Rust chỉ gửi `glass` sau khi tween dừng, extension fade-in 120 ms, ẩn ngay khi bắt đầu animation | A/B 10 chu kỳ mở/đóng: CPU shell có kính ≤ không kính + 1 điểm. Xem ghi chú T6 |
| T7 ⏸ | Bộ đo: `measure-live.py` (CPU/GPU/RSS), khung rớt bằng `sysprof-cli` hoặc đo `presented` của stage trong chế độ debug của extension, vòng 100 chu kỳ đo RSS | Ghi số vào `docs/perf-baseline.md`, mọi ngưỡng ở `decisions.md` đạt. **Treo:** bộ đo xong (`make perf`), lần đo đầu 5/8 đạt, đo lại sau, xem §9 |
| T8 ⏸ | `Makefile`: `build`, `install`, `uninstall`, `backup`, `restore`, `test` (cargo + headless). `uninstall` trả đồng hồ, gỡ khỏi `enabled-extensions`, xoá binary/schema | Trên máy này: install → đăng nhập lại → uninstall → không còn file nào, `enabled-extensions` như trước. **Treo:** install và đăng nhập lại đã đạt, còn bước uninstall, xem §9 |
| T9 ⏸ | Checklist phiên thật (bản sản phẩm), ảnh duyệt ở eDP-1 144 Hz và DP-2 60 Hz | Toàn bộ mục checklist được đánh dấu. **Treo:** chưa làm, xem §9 |

### Ghi chú T8: cài đặt

`Makefile` gọi `tools/install/{install,uninstall,backup,restore}.sh` (dùng chung `common.sh`).
- `install` cài bản copy, không symlink. Binary được chép ra file tạm rồi đổi tên, nên cài đè được khi tiến trình cũ đang chạy. Extension được dựng ở thư mục tạm rồi thay một lần. Chỉ thêm UUID vào cuối `enabled-extensions` và bỏ khỏi `disabled-extensions`, thứ tự còn lại giữ nguyên. Từ chối cài khi spike đang bật, vì hai bên chiếm cùng chỗ và cùng dời đồng hồ.
- `uninstall` tắt extension trong shell đang chạy (trả đồng hồ, kill tiến trình), bỏ UUID khỏi hai danh sách, xoá extension, binary, `~/.local/share/nusa-island` và cài đặt dconf.
- `backup` ghi `manifest.txt` + `settings.ini` (dconf dump) + `data/`, quyền 600, không ghi đè file có sẵn. `restore` kiểm từng mục trong tar trước khi giải nén: chỉ nhận đúng các mục trên, từ chối đường dẫn tuyệt đối, `..`, symlink.

`tests/install/run.sh` (20 check, sandbox HOME/XDG/dconf riêng) kiểm cả việc **bản đã cài** nạp được trong gnome-shell headless với `client-path` mặc định, để bắt lỗi thiếu file trong danh sách cài. Lỗi bắt được khi viết: máy mới chưa có `~/.local/share/gnome-shell/extensions` thì `mktemp` hỏng.

### Ghi chú T6: kính

`extension/glass.js` có 5 actor mang `Shell.BlurEffect` (BACKGROUND, radius 14): một mảnh thân và 4 dải xấp xỉ góc bo dưới. Chúng là con của layer notch, nằm dưới actor giữ cửa sổ (`NotchLayer.addUnderlay`), nên tự đi theo translation khi ghép thanh, tự ẩn cùng layer khi overview/fullscreen, và không bao giờ đè lên notch dù Mutter restack. Kính ẩn ngay khi nhận `null` (Rust gửi `null` ở lúc đổi đích, trước khung chuyển động đầu tiên) và hiện bằng fade-in 120 ms khi nhận dải. Khoá GSettings `glass` tắt/bật kính ngay, không cần bật lại extension.

Hai điều đo được trong lúc làm:
- **Bẫy 12 của spike là thật:** container có opacity < 255 bị Clutter vẽ qua FBO riêng (`AUTOMATIC_FOR_OPACITY`), khi đó BlurEffect BACKGROUND đọc FBO rỗng. Đã đặt `offscreen_redirect: 0` cho container và các mảnh, để opacity truyền xuống thành paint opacity.
- **Mỗi lần đổi opacity là một lần blur lại** (~1,6 ms CPU shell). Fade bằng ease theo khung tốn 7 lần blur ở 60 Hz và 17 lần ở 144 Hz, đẩy A/B lên +0,98 điểm (sạch) và +1,23 điểm (có extension người dùng), vượt ngưỡng. Fade theo 3 bậc (opacity 1/3, 2/3, 1 ở 0, 60, 120 ms) thì luôn chỉ 3 lần, không phụ thuộc tần số quét.

Kết quả 2026-12-05, 1920×1080@60. A/B gồm 10 chu kỳ mở/đóng mỗi block, thứ tự ABBA ABBA, lấy trung vị:

| | Sạch | MacTahoe + 6 extension (có `blur-my-shell`, `liquid-glass`) |
|---|---|---|
| CPU shell khi mở/đóng: có kính / không kính | 3.61% / 2.92% (**+0.69**) | 5.8% / 5.11% (**+0.69**) |
| Mở rồi giữ yên 8 s: số khung stage, CPU có/không kính | 0 khung, 0.12% / 0.12% | 0 khung, 0.12% / 0.25% |
| Kính hiện lần đầu / đủ đục (tính từ lúc gửi `open`) | 395.8 / 516.5 ms | 391 / 512.6 ms |
| Đóng: kính còn hiện sau khi gửi `close` | không lần nào | không lần nào |
| Độ lệch chuẩn độ sáng sau dải kính (chữ đen trên nền trắng), có / không blur | 17.4 / 55.35 | 26.71 / 49.33 |

Block đầu tiên có kính lần nào cũng cao hơn hẳn (5–6%), nhiều khả năng do biên dịch shader blur ở lần dùng đầu. Ngưỡng ở phiên thật 144 Hz đo ở T7.

### Ghi chú T5: ẩn/hiện, đồng hồ, ghép thanh

Luật của quyết định 10 nằm trong `extension/revealPolicy.js`: một reducer thuần, nhận sự kiện (`edge`, `panel`, `hover`, `expanded`, `hideTimeout`, `visible`, `clientRestarted`) và trả về trạng thái mới cùng các action (`reveal`, bật/tắt timer ẩn). Có 13 test chạy bằng `node --test tests/unit`. `revealController.js` nối reducer đó với timer GLib và tiến trình notch. Timer chỉ tồn tại khi notch đang hiện. Các ngưỡng là khoá GSettings: `pressure-threshold` 100 px, `pressure-timeout` 1000 ms, `hide-delay` 1000 ms, `reveal-cooldown` 500 ms.

- **Không có hidetopbar:** `edgeBarrier.js` dựng một `Layout.PressureBarrier` rộng 232 px ở giữa mép trên, `ActionMode.NORMAL`, bỏ qua khi đang giữ nút chuột. Notch hiện lên ở dạng viên nang ghép giữa thanh, vì thanh luôn hiện.
- **Có hidetopbar:** không dựng rào riêng. Thanh trượt xuống quá nửa là tín hiệu hiện (`reason: panel`). Thanh thu lên thì notch ẩn theo, trừ khi con trỏ đang ở trên notch hoặc notch đang mở rộng. Khi đó notch tách khỏi thanh, bám mép trên, và khi chuột rời đi thì quay về luật đếm giờ ẩn.
- **Sửa lỗi spike:** khi notch mở rộng thì bỏ translation của layer, nên panel mở rộng luôn bám mép trên ở giữa màn hình. Thu gọn xong thì translation trở về đúng chỗ ghép hiện tại.
- **Overview/fullscreen:** layer ẩn, Rust nhận `visible false` và về `hidden` ngay, kể cả khi đang mở rộng. Khoá máy không cần xử lý riêng, vì `session-modes: ["user"]` khiến gnome-shell tắt extension khi khoá.

**S14 (đã trả lời):** hai rào chồng nhau ở mép trên đều nhận `hit`. Rào thử đặt đúng chỗ của rào riêng vẫn trigger, trong khi thanh của hidetopbar cũng trượt xuống. Vì vậy khi có hidetopbar mà vẫn dựng rào riêng, một lần đẩy sẽ kích hoạt cả hai. Proj dùng tín hiệu thanh trượt xuống của hidetopbar thay cho rào riêng, như quyết định 10a.

**Bẫy mới:** `Meta.BarrierEvent.grabbed` luôn là `true` trên Mutter 18 (backend native), kể cả khi không giữ nút nào. Lọc theo trường này sẽ chặn mọi lần đẩy, nên phải lọc theo nút chuột qua `global.get_pointer()`.

Kết quả 2026-12-05 (20 vòng tắt/bật mỗi lượt, 0 CRITICAL / JS ERROR / JS WARNING):

| | Sạch (31 check) | MacTahoe + 6 extension, có `liquid-glass` + `hidetopbar` (26 check) |
|---|---|---|
| Hiện | rào riêng, 6.2 ms sau khi đẩy xong | thanh trượt xuống, notch ghép sau 5.4 ms |
| Chuột rời → ẩn | 1010.2 ms (hide-delay 1000) | thanh thu lên → ẩn sau 74.9 ms |
| Đẩy lại trong cooldown, đẩy khi giữ nút chuột | không hiện | (không áp dụng) |
| Click mở rộng → chuột rời → thu gọn rồi ẩn | 1409.8 ms | 1411.3 ms. Panel mở rộng giữ nguyên khi thanh thu lên |
| Lệch khi ghép (translation) | [0, 0] | [0, 3] (lề trên của liquid-glass), mở rộng thì về [0, 0] |
| Bật → cửa sổ ghim (trung vị) | 193.1 ms | 241.4 ms |

### Ghi chú T4: kịch bản headless

`tests/headless/run.sh` chạy extension sản phẩm cùng harness `tests/headless/harness/` (UUID `nusa-island-test@…`, chỉ để test) trong gnome-shell headless tách sandbox, trỏ `client-path` vào `target/debug/nusa-island`. Harness kiểm bằng pick của Clutter và con trỏ ảo, ghi `report.json` và ảnh chụp. Script thoát khác 0 nếu có check hỏng, log có `CRITICAL`/`JS ERROR`/`JS WARNING`, hoặc tiến trình notch còn sống sau khi shell tắt.

Kết quả 2026-12-05, 1920×1080@60, 16/16 check đạt cả hai lượt:

| | Sạch | Theme MacTahoe + 6 extension của người dùng¹ |
|---|---|---|
| Bật → cửa sổ đã ghim (trung vị / max, 20 vòng) | 214 / 236 ms | 248 / 690 ms |
| Tắt → không còn layer, cửa sổ, tiến trình | 33 / 36 ms | 32 / 594 ms |
| `kill -9` → respawn và ghim lại | 1294 ms (trễ respawn 1 s) | 1387 ms |
| Client gửi `ready` sau spawn | ~190 ms | ~190 ms |

¹ `user-theme`, `dash-to-dock`, `blur-my-shell`, `liquid-glass`, `hidetopbar`, `compiz-alike-magic-lamp-effect`, kèm dconf thật của chúng.

Hai lỗi chỉ lộ trong gnome-shell thật:
- **Cửa sổ không bao giờ map.** Lúc ẩn, `Stage` không vẽ gì nên cây render rỗng, GTK bỏ qua render và commit surface không kèm buffer. Broadway vẫn chụp được nên T3 không thấy. Sửa: mọi khung đều vẽ một lớp trong suốt phủ cả surface (`paint::draw_clear_surface`). Cũng nhờ đó khung cuối của chuyển động thu gọn không bị giữ lại trên màn hình.
- **Tắt một extension thì gnome-shell tạm tắt rồi bật lại mọi extension bật sau nó** (`_callExtensionDisable`), và thứ tự lúc khởi động theo thứ tự nạp thư mục chứ không theo `enabled-extensions`. Harness vì vậy giữ kịch bản qua `disable()`. Extension sản phẩm cũng bị tắt/bật kiểu này khi người dùng tắt một extension bật trước nó: vòng 20 lần ở trên chính là kiểm điều đó.

### Ghi chú T2: chuyển động theo video

Đo lại bề rộng notch từng khung trong video (`tools/video-notch-width.py`) cho thấy mốc "63% sau 133 ms, 92% sau 200 ms" trong README spike không khớp với spring nào mà vẫn không vọt lố. Video có khung lặp, nên mỗi mốc lệch được ±1 khung. Đường cong thật là ease-out: nhanh nhất lúc đầu, không vọt lố, dừng hẳn sau ~370–400 ms. Fit cả hai lần chuyển động (mở khung 42→55, thu khung 105→119):

| Đường cong | Sai số rms | Về sát đích (1 px) |
|---|---|---|
| Spring spike (response 0,38, damping 0,92) | 6,6% | 590 ms |
| Spring tốt nhất có điều kiện dừng ≤ 420 ms | 6,2% | 417 ms |
| Hàm mũ τ = 98 ms | 3,6% | 671 ms |
| **Ease-out `1 − (1 − t)^3,2` trong 400 ms (chọn)** | **3,8%** | **400 ms** |

Đổi đích giữa chừng thì chạy lại 400 ms từ vị trí hiện tại: vị trí liền mạch, vận tốc đổi đột ngột, chấp nhận được. Kiểm bằng mắt ở T3.

## 7. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Tiến trình Rust khởi động chậm hơn Python làm extension lỡ `window-created` | Extension đã nhận actor qua `owns_window` không phụ thuộc thời gian. Đo trong T4: `ready` ~190 ms sau spawn, cửa sổ ghim ~215 ms |
| Sau khi đổi code extension phải đăng xuất mới nạp lại (Wayland) | Phát triển bằng nested `gnome-shell --devkit` và headless. Chỉ cài phiên thật ở T8/T9 |
| `liquid-glass` truy cập `St.BoxLayout` đã huỷ khi đăng xuất (thấy trong log 16:30:58, tiến trình cũ) | Kiểm trong T5 xem việc dời `dateMenu` có góp phần không: so log đăng xuất khi có và không có extension |
| Nền CPU shell ≈5–6% (extension khác + terminal) che mất chênh lệch nhỏ | Luôn đo A/B xen kẽ trong cùng phiên, không so với số cũ |

## 8. Còn chờ người dùng (từ checklist spike, cần thao tác tay)

Đồng hồ ở góc phải và trở về giữa khi tắt; click mở/đóng; (sau T5) lướt chuột qua mép trên không làm notch hiện, kéo cửa sổ lên mép không làm notch hiện; click xuyên cạnh notch; overview; video fullscreen; Super+L; Alt-Tab/dock; `tiling-assistant`; `hidetopbar` gọi panel; thanh trượt xuống/lên; cắm/rút DP-2. Kết quả không chặn T0–T3 (phía Rust), nhưng chặn T4–T5 nếu có mục hỏng.

## 9. Việc còn treo khi đóng tạm

Mốc 1 đóng tạm ngày 2026-12-05 để chuyển sang các mốc sau. Các việc dưới đây **chưa xong**. Chủ dự án chốt làm sau khi hoàn thành toàn bộ các mốc. Khi làm xong việc nào thì đánh ✅ cho việc đó ở §6. Làm xong hết thì bỏ chữ "tạm" ở đầu file.

| # | Việc treo | Đã có | Còn thiếu | Cần người dùng |
|---|---|---|---|---|
| 1 | **T7: hiệu năng** | Bộ đo `tools/perf/` + `make perf`, 19 unit test. Lần đo 2 (nền sạch, 22:06) đạt 5/8: [`perf-baseline.md`](perf-baseline.md) | Kính +1,78 điểm (ngưỡng 1,0; có thể do khối đầu biên dịch shader, cần khối khởi động rồi đo lại). 6 khung rớt `late_content` phải về 0. 1/40 lần notch tự đóng sớm. Đo DP-2 60 Hz | Đóng Edge, VS Code và các app đang vẽ liên tục, để máy yên ~10 phút, không tắt máy |
| 2 | **T8: kiểm gỡ cài trên máy thật** | `make install` + đăng nhập lại đã đạt (2026-12-05 19:09). `tests/install/run.sh` đạt trong sandbox | `make uninstall` trên phiên thật: không còn file nào, `enabled-extensions` như trước khi cài, rồi cài lại | Đồng ý gỡ notch tạm thời, đăng xuất/đăng nhập |
| 3 | **T9: checklist phiên thật** | Kịch bản headless của T4/T5 đạt | Toàn bộ mục ở §8, và ảnh duyệt ở eDP-1 144 Hz và DP-2 60 Hz | Thao tác tay từng mục (chuột, Super+L, fullscreen, cắm/rút DP-2) |
| 4 | **T3: xem bằng mắt** | Snapshot Broadway đạt | Xem trong nested shell: vận tốc khi đổi đích giữa chừng (mở rồi đóng ngay) | Xem và xác nhận |

Rủi ro khi để treo: các mốc sau xây trên nền chưa kiểm đủ. Mục 1 là hàng rào hồi quy hiệu năng: nếu đo lại muộn, phải tách chi phí của Mốc 1 khỏi chi phí của các mốc sau, bằng cách A/B tắt từng feature.
