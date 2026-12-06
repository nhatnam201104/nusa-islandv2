# Giao thức extension ↔ tiến trình Rust

Quyết định 11: pipe stdin/stdout, **mỗi dòng một object JSON**, có trường `"t"` (type). Dòng tối đa 64 KiB (`MAX_LINE_BYTES`). Bên nhận bỏ qua và ghi log dòng không hợp lệ (JSON hỏng, `t` lạ, thiếu trường, giá trị vô nghĩa), không crash. Trường thừa thì bỏ qua, để bản cũ đọc được tin mới.

**Tên tin** (nền chung Q1): tin của core không có tiền tố (`hello`, `open`…). Tin của feature có dạng `<feature>.<tên>`, ví dụ `media.state`. Tiền tố chọn parser của feature: `crates/nusa-island/src/protocol/mod.rs` định tuyến, mỗi feature parse tin của mình ở `crates/nusa-island/src/feature/<feature>/protocol.rs`. Tiền tố lạ, tiền tố hoặc tên rỗng (`.x`, `media.`) là lỗi.

**Phiên bản:** `PROTO_VERSION = 1`. Thêm tin hay thêm trường là thay đổi cộng thêm, không tăng phiên bản (extension và binary luôn được cài cùng nhau). Chỉ tăng khi đổi nghĩa một tin đã có.

**Quy tắc sửa file này:** mỗi mốc chỉ sửa mục của feature mình (`tools/feature-scope.txt`). Tin chưa có code thì không ghi vào đây.

## core (Mốc 1)

### Extension → Rust (stdin)

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `hello` | `proto: 1`, `monitor: {w,h,scale}` (không có tần số quét: Mutter 18 không cho JS đọc; Rust lấy từ `gdk::Monitor` nếu cần) | Gửi ngay sau spawn. Rust trả `ready` |
| `open` / `close` / `toggle` | `reason: "hover"\|"click"\|"key"` | Lệnh mở/đóng |
| `dock` | `w`, `h` hoặc `null` | Ghép vào thanh (viên nang) hoặc về dạng dính mép |
| `visible` | `on: bool` | Layer bị ẩn (overview/fullscreen): Rust về `hidden` ngay, **dừng mọi animation/timer**. Hiện lại thì vẫn ẩn, chờ `reveal` |
| `reveal` | `on: bool`, `reason: "hover"\|"edge"\|"panel"\|"key"\|"activity"` | Extension quyết định hiện/ẩn dạng thu gọn theo quyết định 10 (giữ mép trên, rào áp lực, chuột rời 1 s). Rust chỉ vẽ, không tự đoán hover |
| `home_slots` | `slots: string[]` | Đồng bộ danh sách & thứ tự các ô trên màn `Home` từ GSettings `home-slots` (`media`, `timer`, `mixer`, `meters`, `week`) |
| `step_tab` | `dir: "prev"\|"next"` | Chuyển sang tab đang bật liền trước/liền sau theo thanh tab (xoay vòng, bỏ qua tab mờ) |

### Rust → extension (stdout)

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `ready` | `proto: 1`, `version` | Bắt tay xong |
| `state` | `expanded: bool`, `view` | Đổi trạng thái (cho log và phép đo) |
| `activity` | `on: bool`, `kind?: "long"\|"short"` | Có/không có activity cần hiện dạng thu gọn (`kind` có mặt khi `on: true`: `"short"` tự hiện OSD, `"long"` không tự hiện; nền chung T3–T4: mới nhất thắng) |
| `hover` | `on: bool` | Con trỏ vào/rời vùng nhận click của notch. Chỉ gửi khi đổi; về `hidden` thì tự gửi `false`. Extension dùng để đếm giờ ẩn (quyết định 10d) |
| `glass` | `rect: [x,y,w,h,r]` hoặc `null` | Chỉ gửi khi panel **đã đứng yên** (S12) |
| `home_slots` | `slots: string[]` | Lưu lại cấu hình các ô trên màn `Home` sau khi người dùng kéo-thả đổi chỗ hoặc ẩn/khôi phục widget |
| `log` | `level`, `msg` | Log về journal của shell (stderr vẫn có) |

## media (Mốc 2)

Kế hoạch: `docs/milestone-2-plan.md` Ghi chú T1 (`media.state`, `media.control`).

### Extension → Rust (stdin — media)

<!-- media:in -->

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `media.control` | `action: "play"\|"pause"\|"play_pause"\|"next"\|"prev"` | Điều khiển player chính hiện tại |
| `media.control` | `action: "seek"`, `ms: number` (số nguyên không âm, ms tuyệt đối) | Tua đến vị trí `ms` |
| `media.control` | `action: "shuffle"`, `on: bool` | Bật/tắt trộn bài |

```json
{"t":"media.control","action":"play_pause"}
{"t":"media.control","action":"seek","ms":90000}
{"t":"media.control","action":"shuffle","on":true}
```

### Rust → extension (stdout — media)

<!-- media:out -->

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `media.state` | `player: string\|null`, `status`, `title`, `artist`, `album`, `art`, `length_ms`, `position_ms`, `at_ms`, `rate`, `can`, `shuffle` | Trạng thái đầy đủ của player chính (hoặc `player: null` khi không có player) |

- `status`: `"playing" \| "paused" \| "stopped"`.
- `art`: đường dẫn tuyệt đối tới ảnh bìa (`string \| null`), `null` khi đang tải hoặc lỗi; gửi lại `media.state` khi ảnh tải xong.
- `length_ms`: `number \| null` (`null` khi không rõ độ dài hoặc `<= 0`).
- `at_ms`: mốc đồng hồ monotonic (`glib::monotonic_time() / 1000`, ms) lúc ghi nhận `position_ms`, để extension ngoại suy `position_ms + (now - at_ms) * rate` khi `status === "playing"`.
- `can`: `{play, pause, next, prev, seek, shuffle}` (tất cả `bool`).

```json
{"t":"media.state","player":"firefox.instance_1_23","status":"playing","title":"…","artist":"…","album":"…","art":"/home/…/.cache/nusa-island/art/<sha256>","length_ms":215000,"position_ms":70000,"at_ms":123456789,"rate":1.0,"can":{"play":true,"pause":true,"next":true,"prev":true,"seek":true,"shuffle":false},"shuffle":false}
```

```json
{"t":"media.state","player":null}
```

---

## system (Mốc 3)

Kế hoạch: Mốc 3 (`system.*`, OSD và mixer) và Mốc 3b (`View::MusicOutput`).

### Extension → Rust (stdin — system)

<!-- system:in -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `system.osd` | `kind: "volume"\|"mic"\|"brightness"`, `level: f64` (`[0.0, 1.5]`), `muted?: bool`, `icon?: string\|null`, `label?: string\|null` | OSD từ GNOME Shell (`OsdWindowManager`) đẩy vào notch thu gọn (1500 ms) |
| `system.audio_state` | `master: AudioNode\|null`, `apps: AudioNode[]` (`{id: u32, name: string, volume: f64 [0.0, 1.5], muted: bool, icon?: string\|null}`), `outputs?: AudioOutput[]` (`{id: u32, name: string, origin?: string\|null, icon?: string\|null, active: bool}`) | Trạng thái loa chính, các ứng dụng phát âm và danh sách thiết bị đầu ra (`Gvc`) cho `HomeSlot::Mixer` & `View::MusicOutput` |

### Rust → extension (stdout — system)

<!-- system:out -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `system.audio_cmd` | `cmd: "set_volume"`, `volume: f64` | Đổi âm lượng loa chính (`[0.0, 1.5]`) |
| `system.audio_cmd` | `cmd: "set_mute"`, `muted: bool` | Tắt/bật tiếng loa chính |
| `system.audio_cmd` | `cmd: "set_stream_volume"`, `id: u32`, `volume: f64` | Đổi âm lượng một stream ứng dụng theo `id` |
| `system.audio_cmd` | `cmd: "set_stream_mute"`, `id: u32`, `muted: bool` | Tắt/bật tiếng một stream ứng dụng theo `id` |
| `system.audio_cmd` | `cmd: "set_output"`, `id: u32` | Chọn thiết bị đầu ra âm thanh mặc định theo `id` |

---

## clipboard (Mốc 4)

Kế hoạch: Mốc 4 (`clipboard.*`).

### Extension → Rust (stdin — clipboard)

<!-- clipboard:in -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `clipboard.copied` | `text: string` (UTF-8 khác rỗng, `<= 32 KiB`) | Văn bản vừa được copy vào `St.ClipboardType.CLIPBOARD` từ extension |
| `clipboard.config` | `max_items: number` (`10..=1000`, mặc định `200`) | Đồng bộ giới hạn số mục chưa ghim từ GSettings `clipboard-max-items` |

```json
{"t":"clipboard.copied","text":"xin chào"}
{"t":"clipboard.config","max_items":200}
```

### Rust → extension (stdout — clipboard)

<!-- clipboard:out -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `clipboard.write` | `text: string` | Yêu cầu extension ghi lại `text` vào `St.ClipboardType.CLIPBOARD` (kèm chặn vòng lặp 1 lần) |

```json
{"t":"clipboard.write","text":"xin chào"}
```

---

## lockscreen (Mốc 5)

Không có tin riêng: dùng tin `media.*` mà session chuyển tiếp (nền chung Ghi chú T8).

---

<!-- ======================================================================== -->
<!-- Vùng ngăn cách tĩnh giữa lockscreen và calendar (không sửa các dòng này) -->
<!-- ======================================================================== -->

## calendar (Mốc 6a)

Kế hoạch: `docs/milestone-6a-plan.md` (`calendar.*`).

### Extension → Rust (stdin — calendar)

<!-- calendar:in -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `calendar.config` | `sync_eds: bool`, `focus_min: u16` (`5..=60`), `break_min: u16` (`1..=30`), `sound: bool` | Đồng bộ 4 khoá GSettings (`calendar-sync-eds`, `timer-focus-minutes`, `timer-break-minutes`, `timer-sound`) |
| `calendar.timer_cmd` | `action: "start"\|"pause"\|"resume"\|"reset"` | Điều khiển đồng hồ Pomodoro từ extension hoặc Lock screen |
| `calendar.add_event` | `title: string` (khác rỗng, `<= 200` ký tự), `start_ts: i64`, `end_ts: i64` (`>= start_ts`), `all_day: bool` | Thêm sự kiện cục bộ vào SQLite (`local_events`) |
| `calendar.delete_event` | `id: i64` (`> 0`) | Xoá một sự kiện cục bộ theo `id` |

```json
{"t":"calendar.config","sync_eds":true,"focus_min":25,"break_min":5,"sound":true}
{"t":"calendar.timer_cmd","action":"pause"}
{"t":"calendar.add_event","title":"Họp nhóm","start_ts":1796544000,"end_ts":1796547600,"all_day":false}
{"t":"calendar.delete_event","id":1}
```

### Rust → extension (stdout — calendar)

<!-- calendar:out -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `calendar.timer_state` | `phase: "idle"\|"running"\|"paused"`, `mode: "focus"\|"break"`, `total_ms: u64`, `remaining_ms: u64`, `at_ms: i64` | Chỉ phát khi đổi pha / đổi mốc / `ready` (KHÔNG phát 1 Hz); `at_ms` theo đồng hồ monotonic (`glib::monotonic_time() / 1000`) |
| `calendar.timer_done` | `mode: "focus"\|"break"`, `play_sound: bool` | Phát khi hết giờ đếm ngược; extension phát âm thanh nếu `play_sound === true` |

```json
{"t":"calendar.timer_state","phase":"running","mode":"focus","total_ms":1500000,"remaining_ms":1500000,"at_ms":123456789}
{"t":"calendar.timer_done","mode":"focus","play_sound":true}
```

---

<!-- ======================================================================== -->
<!-- Vùng ngăn cách tĩnh giữa calendar và tray (không sửa các dòng này)       -->
<!-- ======================================================================== -->

## tray (Mốc 6b)

Kế hoạch: `docs/milestone-6b-plan.md` (`tray.*`).

### Extension → Rust (stdin — tray)

<!-- tray:in -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `tray.dnd_hover` | `active: bool` | Báo con trỏ giữ kéo tệp ở dải giữa mép trên (`active: true` chuyển sang `View::Tray` khi `tray-enabled = true`) |
| `tray.config` | `enabled: bool`, `max_items: number` (`10..=200`, mặc định `50`) | Đồng bộ cấu hình từ GSettings `tray-enabled` và `tray-max-items` |
| `tray.add_uris` | `uris: string[]` (tối đa `64` URI/lần, mỗi URI `<= 4096` byte, bắt đầu bằng `file://`) | Thêm danh sách URI tệp cục bộ vào khay (bỏ qua URI không giải mã được hoặc tệp không tồn tại) |
| `tray.clear` | — | Xoá toàn bộ mục đang giữ trong khay |

```json
{"t":"tray.dnd_hover","active":true}
{"t":"tray.config","enabled":true,"max_items":50}
{"t":"tray.add_uris","uris":["file:///tmp/example.txt"]}
{"t":"tray.clear"}
```

### Rust → extension (stdout — tray)

<!-- tray:out -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `tray.status` | `count: number` | Số lượng mục hiện có trong khay (tuyệt đối không gửi đường dẫn hay tên tệp) |

```json
{"t":"tray.status","count":2}
```

---

<!-- ======================================================================== -->
<!-- Vùng ngăn cách tĩnh giữa tray và notifications (không sửa các dòng này)  -->
<!-- ======================================================================== -->

## notifications

Đồng bộ 2 chiều với `Main.messageTray` của GNOME Shell (`View::Notifications` `625 × 248 px`, banner thu gọn `390 × 43 px`).

### Extension → Rust (stdin — notifications)

<!-- notifications:in -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `notifications.config` | `enabled: bool`, `banner_preview: bool`, `dnd: bool`, `max_items: number` (`10..=200`) | Đồng bộ GSettings (`notifications-enabled`, `notifications-banner-preview`, `notifications-max-items`) và `org.gnome.desktop.notifications` (`show-banners`) |
| `notifications.sync` | `items: NotificationItem[]` (`<= 200` mục) | Đồng bộ toàn bộ danh sách thông báo đang hoạt động (rỗng khi khoá màn hình hoặc tắt feature) |
| `notifications.incoming` | `item: NotificationItem` (`id`, `app_name`, `icon?`, `title`, `body`, `timestamp_ms`, `urgency`, `resident`) | Báo thông báo mới vừa tới (bật banner ngắn `3000 ms` nếu thoả điều kiện) |

```json
{"t":"notifications.config","enabled":true,"banner_preview":true,"dnd":false,"max_items":50}
{"t":"notifications.incoming","id":1,"app_name":"Chat","icon":"mail-unread-symbolic","title":"Tin nhắn mới","body":"Xin chào","timestamp_ms":1796544000000,"urgency":"normal","resident":false}
{"t":"notifications.sync","items":[]}
```

### Rust → extension (stdout — notifications)

<!-- notifications:out -->
| `t` | Trường | Ý nghĩa |
|---|---|---|
| `notifications.activate` | `id: u64` | Kích hoạt thông báo tương ứng trong GNOME Shell và thu gọn notch |
| `notifications.dismiss` | `id: u64` | Đóng/xoá một thông báo khỏi `Main.messageTray` (`DISMISSED`) |
| `notifications.clear` | — | Xoá toàn bộ thông báo không phải `resident` |
| `notifications.set_dnd` | `dnd: bool` | Cập nhật khoá `show-banners` của `org.gnome.desktop.notifications` (`!dnd`) |

```json
{"t":"notifications.activate","id":1}
{"t":"notifications.dismiss","id":1}
{"t":"notifications.clear"}
{"t":"notifications.set_dnd","dnd":true}
```
