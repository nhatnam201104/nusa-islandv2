# Kế hoạch Mốc 2: Media (MPRIS)

> Ngày lập: 2026-12-05. Đầu vào: `docs/decisions.md` (quyết định 2, 10e, lộ trình, ngân sách), `docs/foundation-plan.md` (khung feature, phạm vi file, luật bắt buộc ở Ghi chú T2/T8), mẫu màn của spike `spikes/notch-window/extension/nook/views/{collapsed,music,media_parts,home}.py`.
> Spike là **mẫu hành vi và toạ độ**, viết lại bằng Rust. Dữ liệu giả của spike (`fake.py`) không vào sản phẩm.

## 1. Mục tiêu (Goal)

Có nhạc đang phát ở bất kỳ trình phát nào có MPRIS (Firefox, Chrome, Spotify, điện thoại qua Bluetooth `mpris-proxy`…) thì:
- Notch **tự hiện dạng thu gọn** (quyết định 10e): ảnh bìa bên trái, sóng nhạc bên phải. Dừng phát thì tự ẩn sau `hide-delay`.
- Click mở **màn home** có **ô Media** thật (ảnh bìa, tên bài, nghệ sĩ, tiến độ, lùi/phát/tiến). Bấm ảnh bìa thì sang **màn nhạc** 365 × 193 (thêm tua, shuffle).
- **Cuộn trên vùng media để đổi bài.**
- Giao thức `media.*` đủ để Mốc 5 (lock screen) dùng lại mà không sửa code Mốc 2.

Mọi ngưỡng ở `decisions.md` vẫn đạt, kể cả dòng "Đang phát nhạc, notch thu gọn".

## 2. Ngoài phạm vi

| Thứ | Vì sao / thuộc mốc nào |
|---|---|
| Màn `music-output` (chọn loa, âm lượng từng app) | Thiết bị âm thanh thuộc Mốc 3. Nút loa trên màn nhạc **không vẽ** ở mốc này |
| Màn `music-lyrics`, `music-lyrics-full` | Không có nguồn lời ổn định: hầu như không player nào điền `xesam:asText`, còn lấy lời trên mạng thì vướng bản quyền. Để 6+ |
| Sóng nhạc theo âm thanh thật (PipeWire) | Cần stream capture + thread riêng, trái Q2 của nền chung, thêm chi phí. Mốc này dùng sóng giả (Q4) |
| Huy hiệu "HQ" của spike | Không có dữ liệu nào cho biết chất lượng. Bỏ |
| Phím media (Play/Next trên bàn phím) | `gsd-media-keys` của GNOME đã làm. Không đụng |
| Chọn tay player chính | Chọn tự động theo Q1. UI chọn player để sau nếu cần |
| Hiện media trên lock screen | Mốc 5. Mốc này chỉ cấp tin `media.*` |

## 3. Điều kiện bắt đầu

| # | Điều kiện | Kiểm |
|---|---|---|
| B1 ✅ | Nền chung đóng tạm (2026-12-06, chủ dự án chốt): T1–T10 và tài liệu T11 đã xong (`ActivityBoard`, `notch/content.rs`, thanh tab, `home.rs`, `tools/feature-scope.sh`, `docs/adding-a-feature.md`); phần đo hiệu năng phiên thật T11 hoãn sang sau Mốc 2–3 | Merge `foundation` vào `main`, rồi `tools/feature-scope.sh media main` chạy được |
| B2 ✅ | Hợp đồng `Ports` có đường **xin đổi màn**: `Ports::select(View)` → `Model::select` (nền chung T2, 2026-12-05). Đang mở rộng thì chuyển màn; chưa mở rộng thì chỉ nhớ màn cho lần mở sau | Đã có trong lõi, không cần nhánh lõi riêng |
| B3 ✅ | Phạm vi `media` trong `tools/feature-scope.txt` mở từ `tests/headless/harness/mediaSteps.js` thành `tests/headless/harness/media*`, để chứa player MPRIS giả (T11) | Đã chốt trong `tools/feature-scope.txt` (nền chung T10) |
| B4 ✅ | Các câu hỏi §5 đã chốt (2026-12-05) | Đánh ✅ trong bảng §5 |

Làm trong worktree riêng, nhánh `m2-media`. Trước **mỗi** lần merge: `tools/feature-scope.sh media main` = 0 lỗi.

## 4. Phạm vi file

Theo Ghi chú T10 nền chung. Mọi file khác là lõi: cần sửa thì nhánh lõi riêng, merge trước, rồi rebase.

```
crates/nusa-island/src/feature/media/
  mod.rs          đăng ký feature, contributions (tab music, màn music, ô Media, vùng thu gọn)   (T1)
  protocol.rs     MediaIn / MediaOut, test                                                       (T1)
  mpris.rs        glib::Variant → struct thuần (metadata, trạng thái), không bus, test           (T3)
  state.rs        MediaState::apply(event) -> (Self, Vec<Effect>): thuần, test                   (T4)
  service.rs      gio: theo dõi tên bus, PropertiesChanged/Seeked, gọi lệnh                      (T5)
  art.rs          tải ảnh bìa, cache, huỷ khi đổi bài                                            (T6)
  gesture.rs      tích luỹ cuộn → next/prev, khoá thời gian: thuần, test                         (T10)
  view/collapsed.rs  ảnh bìa 21 + sóng nhạc 10 × 10                                              (T2, T7)
  view/parts.rs      header bài, thanh tiến độ, cụm lùi/phát/tiến (dùng chung, như media_parts.py) (T8)
  view/music.rs      màn nhạc 365 × 193                                                          (T8)
  view/home_slot.rs  ô Media 224 × 146 của home                                                  (T9)
  test_player.rs  #[cfg(test)] player MPRIS giả trên gio::TestDBus                               (T5)
extension/features/media.js            nhận media.state, giữ bản mới nhất cho Mốc 5             (T11)
tests/unit/media*.test.mjs             test media.js                                            (T11)
tests/headless/harness/mediaSteps.js   kịch bản headless                                        (T11)
tests/headless/harness/mediaFakePlayer.js  player MPRIS giả trong harness (cần B3)              (T11)
docs/protocol.md                       chỉ mục "media"                                          (T1)
docs/milestone-2-plan.md               file này
```

Không thêm crate mới nếu không có lý do ghi ở Ghi chú của việc đó. `gio`, `glib`, `gdk` đã có qua `gtk`. Băm tên file cache dùng `glib::compute_checksum_for_string`, không thêm crate băm.

## 5. Các điểm phải chốt trước khi code

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| Q1 | Nhiều player cùng lúc thì hiện player nào | ✅ Đã chốt (2026-12-05). **Player chính** = player chuyển sang `Playing` gần nhất. Không ai `Playing` thì giữ player chính cũ (đang `Paused`). Player chính biến khỏi bus thì chọn lại theo luật trên, hết player thì "không có gì". Bỏ qua `org.mpris.MediaPlayer2.playerctld` (nó nhân bản player khác) | Giống cách người dùng nghĩ: "cái vừa bật". Trình duyệt mở nhiều tab có media thì mỗi tab là một instance (`firefox.instance_1_23`), luật này vẫn đúng |
| Q2 | Khi nào media giữ activity | ✅ Đã chốt (2026-12-05). **Chỉ khi player chính `Playing`**: activity loại kéo dài, theo luật mới nhất thắng (Q3 nền chung): OSD của Mốc 3 đè lên thì hết OSD nhạc hiện lại. Đổi bài khi đang phát **không** tính là activity mới. `Paused`/`Stopped`/mất player thì gỡ, notch ẩn sau `hide-delay` | Đúng quyết định 10e ("có nhạc đang phát"). Chuyển bài (Stopped vài trăm ms rồi Playing) đã được `hide-delay` của `ActivityBoard` nuốt |
| Q3 | Ảnh bìa lấy từ đâu | ✅ Đã chốt (2026-12-05). `mpris:artUrl`: `file://` đọc thẳng; `http(s)://` tải qua `gio::File` (gvfs, `/usr/libexec/gvfsd-http` có sẵn trên máy đích), tối đa **4 MiB**, quá **5 s** thì bỏ; cache ở `$XDG_CACHE_HOME/nusa-island/art/<sha256 của URL>`, giữ **64 file**, xoá cũ nhất. Scheme khác hoặc lỗi → ảnh mặc định tự vẽ | Spotify và YouTube trên trình duyệt chỉ cho URL https. Cache ra file vì Mốc 5 (St trong extension) cần **đường dẫn** để nạp ảnh. Cách khác: chỉ nhận `file://` (riêng tư hơn, nhưng mất ảnh bìa của hai nguồn phổ biến nhất) |
| Q4 | Sóng nhạc | ✅ Đã chốt (2026-12-05). **Giả**, 3 cột, **4 khung/giây** (chủ dự án chọn 4 thay vì 6 đề xuất, ưu tiên ngân sách). Chỉ chạy khi: player chính `Playing` **và** vùng thu gọn của media đang hiện **và** layer hiện. Ngoài ra đứng yên ở mức thấp, không timer | Sóng thật cần PipeWire (§2). S13 đo sóng giả 8 khung/giây trong spike Python: shell **+1,7 điểm**, vượt ngưỡng +1,0. T2 kiểm 4 khung/giây đạt ngưỡng |
| Q5 | Cuộn đổi bài | ✅ Đã chốt (2026-12-05). Trên dạng thu gọn khi media giữ activity, ô Media và màn nhạc: **bánh xe chuột 1 nấc = 1 bài** (xuống = tiếp, lên = lùi); **vuốt ngang touchpad** tích luỹ ≥ 40 px (phải = tiếp). Sau mỗi lần đổi, khoá **600 ms**. Player không `CanGoNext`/`CanGoPrevious` thì bỏ qua | Touchpad bắn hàng chục sự kiện mỗi lần vuốt, không khoá thì nhảy nhiều bài. Mốc 3 (âm lượng) không dùng cuộn trên vùng media, nên không tranh nhau |
| Q6 | Tin giao thức (cho Mốc 5) | ✅ Đã chốt (2026-12-05). Rust → ext: **`media.state`** gửi khi đổi (không gửi theo tick tiến độ). Ext → Rust: **`media.control`**. Hình dạng ở Ghi chú T1 | Lock screen (Mốc 5) chỉ được sửa `lockscreen.js`, nên mọi tin nó cần phải có từ Mốc 2. Tiến độ: gửi `position_ms` kèm mốc thời gian và `rate`, bên nhận tự ngoại suy, không cần tin mỗi giây |
| Q7 | Màn nhạc khi không có player | ✅ Đã chốt (2026-12-05). Tab Nhạc **luôn có** trong 7 tab cố định (Q4 nền chung), từ Mốc 2 hết mờ vì feature `media` cấp màn `music`. Không có player: màn nhạc và ô Media hiện trạng thái trống "Không có gì đang phát", nút điều khiển mờ | Tab mờ đi/sáng lại theo player làm người dùng tưởng lỗi |

## 6. Danh sách việc (thứ tự thực hiện)

Mỗi việc xong khi **lệnh kiểm** đạt. Mỗi việc một commit `feat(media): Tn <mô tả>`. Xong thì đánh ✅ và viết "Ghi chú Tn" ở §7 với số đo thật. Mọi việc có Rust đều kèm `cargo clippy -- -D warnings`.

| # | Việc | Lệnh kiểm |
|---|---|---|
| T0 ✅ | Vào việc: tạo worktree `m2-media` từ `main`, đọc `docs/adding-a-feature.md`, chạy đủ bộ test. Xác nhận B1–B4 | `make test` đạt trong worktree. `tools/feature-scope.sh media main` = 0 |
| T1 ✅ | Giao thức: `feature/media/protocol.rs` (`MediaIn::Control`, `MediaOut::State`) theo Ghi chú T1, mục "media" trong `docs/protocol.md`. `mod.rs` đăng ký feature, contributions rỗng tạm. Test trước: parse mọi `action`, `seek` thiếu `ms` → lỗi, `action` lạ → lỗi có nhắc `media`, `encode` của `state` khớp mẫu JSON trong `protocol.md` | `cargo test -p nusa-island feature::media::protocol`, coverage `protocol.rs` ≥ 90% |
| T2 | **Đo sớm sóng nhạc** *(hoãn đo phiên thật sang sau T7–T9; widget sóng dựng trong T7)* (rủi ro lớn nhất, xem §9): `view/collapsed.rs` bản tối thiểu (ảnh mặc định + 3 cột), bật bằng trạng thái `Playing` giả trong test build. A/B trên phiên thật bằng bộ đo T7 Mốc 1: notch thu gọn, sóng chạy 60 s, so với sóng đứng yên, ở 144 Hz và 60 Hz | Ghi số vào Ghi chú T2. **Đạt:** shell ≤ +1,0 điểm, tiến trình Rust ≤ 1,0% CPU. Không đạt thì chọn cách giảm ở Ghi chú T2 **trước** khi làm T3 |
| T3 ✅ | `mpris.rs`: đổi `a{sv}` metadata và `PlaybackStatus`, `CanGoNext`… thành struct thuần. Chịu được dữ liệu lệch chuẩn (Ghi chú T3). Không đụng bus | `cargo test media::mpris`, coverage ≥ 95%. Test dựng `glib::Variant` bằng tay cho từng dòng ở Ghi chú T3 |
| T4 ✅ | `state.rs`: `MediaState` thuần theo Q1, Q2. Sự kiện: player xuất hiện/biến mất, đổi thuộc tính, `Seeked`, lệnh người dùng, ảnh bìa tải xong/lỗi. Effect: `Send(MediaOut)`, `Activity(on)`, `Call(player, method)`, `FetchArt(url)`, `CancelArt`. Hàm `position_at(now_ms)` ngoại suy tiến độ. Nhận `now_ms` từ ngoài | `cargo test media::state`, coverage ≥ 90%. Test đủ các dòng ở Ghi chú T4. `media.state` chỉ phát khi có trường đổi |
| T5 ✅ | `service.rs`: kết nối session bus, `ListNames` + `NameOwnerChanged` lọc `org.mpris.MediaPlayer2.*`, mỗi player `GetAll` một lần rồi theo `PropertiesChanged` + `Seeked` (`DBusConnection::subscribe_to_signal`), gọi `PlayPause`/`Next`/`Previous`/`SetPosition` bằng `call_future`. Đọc lại `Position` **chỉ** khi màn/ô media vừa hiện và khi `Playing` bắt đầu. Không timer định kỳ. `test_player.rs`: player giả trên `gio::TestDBus` | `cargo test media::service` (bus riêng): player xuất hiện → state; đổi bài → state mới; player thoát → chọn lại; gọi lệnh tới đúng player; player không trả lời trong 2 s → log, không treo. Tắt feature (`set_visible(false)` rồi drop) → 0 subscription còn lại |
| T6 ✅ | `art.rs` theo Q3: tải, giới hạn cỡ và thời gian, cache, xoá bớt, **huỷ** (`gio::Cancellable`) khi đổi bài trước khi tải xong, giải mã bằng `gdk::Texture::from_bytes`. Lỗi giải mã → ảnh mặc định | `cargo test media::art`: tên cache ổn định, xoá đúng file cũ nhất khi vượt 64, file > 4 MiB bị bỏ, đổi bài giữa chừng thì ảnh cũ **không** hiện cho bài mới. Thủ công: Spotify web / YouTube trên Firefox và Chrome có ảnh |
| T7 ✅ | Dạng thu gọn hoàn chỉnh: ảnh bìa 21 px bên trái (lề 6, ghép thanh thì lề theo `collapsed.py`), sóng nhạc 10 × 10 cách phải 14, theo cỡ thật khi dính mép (232 × 34) và khi ghép thanh. Timer sóng theo Q4. Bấm → mở home (như Mốc 1) | Broadway: ảnh khớp toạ độ ±1 px ở cả hai dạng. Headless: `Paused` → 0 timer của sóng; layer ẩn → 0 timer |
| T8 ✅ | Màn nhạc 365 × 193 (`view/parts.rs` + `view/music.rs`), toạ độ theo `music.py` `_full_player`: ảnh 54 ở (10, 42), tên/nghệ sĩ ở x = 75, thanh tiến độ y = 114,5, cụm điều khiển y = 153 (shuffle 87, lùi 135, phát 208, tiến 281). Không có nút lời bài hát và nút loa (§2). Kéo/bấm thanh tiến độ để tua khi `CanSeek`. Nhãn thời gian cập nhật **1 lần/giây chỉ khi màn đang hiện và đang `Playing`**. Nút player không hỗ trợ thì mờ và không nhận bấm | Broadway: ảnh khớp toạ độ ±1 px; trạng thái trống (Q7). Headless: bấm phát/tiến/lùi/tua → player giả nhận đúng lệnh; đóng màn → 0 timer |
| T9 ✅ | Ô Media trên home (`set_slot(Media, …)`), toạ độ theo `home.py` `_media`: ảnh 85 ở (12, 38), tên/nghệ sĩ căn giữa ở x = 107 rộng 112, cụm điều khiển cỡ 18 ở y = 90, tiến độ y = 113. Bấm ảnh bìa → màn nhạc qua port đổi màn (B2) | Broadway: khớp toạ độ ±1 px. Headless: bấm ảnh bìa → `state.view = music` |
| T10 ✅ | Cuộn đổi bài: `gesture.rs` thuần theo Q5, nối vào `gtk::EventControllerScroll` ở cả ba vùng *(logic thuần xong; gắn GTK thực hiện ở T7–T9)* | `cargo test media::gesture`, coverage ≥ 95%: bánh xe 1 nấc = 1 lệnh; vuốt ngang 120 px liền = 1 lệnh (khoá); dưới ngưỡng = 0; hết khoá thì nhận tiếp; player không hỗ trợ = 0. Headless: cuộn trên notch thu gọn → player giả nhận `Next` |
| T11 ✅ | Phía extension và kịch bản headless: `extension/features/media.js` nhận `media.state`, giữ bản mới nhất, cho Mốc 5 đọc qua hàm `latest()`; không vẽ gì. `mediaFakePlayer.js`: harness sở hữu tên `org.mpris.MediaPlayer2.nusatest` trên bus riêng của headless, điều khiển được từ kịch bản. `mediaSteps.js` chạy các check ở Ghi chú T11 | `node --test tests/unit` (media.js: giữ bản mới nhất, `destroy` gỡ hết, không ghi tên bài ra log ở mức info). `tests/headless/run.sh` hai lượt (sạch, và kèm extension người dùng): mọi check đạt, 0 CRITICAL / JS ERROR / JS WARNING |
| T12 | Hiệu năng, phiên thật, tài liệu: đo đủ ngân sách bằng bộ đo T7 Mốc 1 (A/B với `main` trước khi merge), ghi vào `docs/perf-baseline.md` mục "Mốc 2". Checklist phiên thật ở Ghi chú T12. Cập nhật lộ trình `decisions.md` và trạng thái `README.md` (hai dòng, trong khối được phép) | Mọi ngưỡng ở `decisions.md` đạt ở 144 Hz và 60 Hz. Checklist được chủ dự án đánh dấu đủ |

## 7. Ghi chú từng việc

### Ghi chú T1: tin `media.*`

**Rust → extension**

```json
{"t":"media.state","player":"firefox.instance_1_23","status":"playing",
 "title":"…","artist":"…","album":"…","art":"/home/…/.cache/nusa-island/art/<sha>",
 "length_ms":215000,"position_ms":70000,"at_ms":123456789,"rate":1.0,
 "can":{"play":true,"pause":true,"next":true,"prev":true,"seek":true,"shuffle":false},"shuffle":false}
```
- Không có player: `{"t":"media.state","player":null}`.
- `status`: `playing` | `paused` | `stopped`. `art`: `null` khi chưa tải xong hoặc lỗi. Gửi lại tin khi ảnh tải xong.
- `at_ms`: đồng hồ monotonic (`glib::monotonic_time() / 1000`) lúc lấy `position_ms`. GJS đọc được cùng đồng hồ bằng `GLib.get_monotonic_time()`, nên bên nhận ngoại suy `position_ms + (now - at_ms) * rate` khi `playing`.
- Gửi lại nguyên trạng sau `ready` (tiến trình restart thì extension nhận lại đủ).

**Extension → Rust**

```json
{"t":"media.control","action":"play_pause"}
{"t":"media.control","action":"seek","ms":90000}
```
`action`: `play` | `pause` | `play_pause` | `next` | `prev` | `seek` (`ms` tuyệt đối) | `shuffle` (`on`). Lệnh tới player chính tại thời điểm nhận. Mốc 2 chưa dùng tin này từ extension (điều khiển nằm trong cửa sổ GTK); có sẵn cho Mốc 5.

Tên bài là dữ liệu cá nhân: không ghi `title`/`artist` ra log ở mức trên `debug`, ở cả hai phía.

- Kết quả T0–T1: `protocol.rs` đạt **99,14%** dòng (`cargo llvm-cov`), 4/4 test parse + encode khớp trực tiếp mẫu JSON trong `docs/protocol.md`, `tools/feature-scope.sh media main` = 0 lỗi.

### Ghi chú T2: đo sớm sóng nhạc

> Hoãn đo hiệu năng phiên thật A/B sang sau khi dựng `view/collapsed.rs` (T7–T9).

Đo A/B xen kẽ ABBA trong cùng phiên như Ghi chú T6 Mốc 1. Nếu vượt ngưỡng, thử theo thứ tự, dừng ở cách đầu tiên đạt:
1. Chỉ widget sóng nhạc bị invalidate (`queue_draw` trên widget 10 × 10, không trên `Stage`). Kiểm bằng `GTK_DEBUG=updates` rằng vùng damage chỉ là ô sóng.
2. Chỉ vẽ lại cột nào đổi độ cao (bỏ khung khi cả 3 cột giữ nguyên mức đã lượng tử hoá).
3. Kính ở dạng thu gọn: kiểm xem dải blur có bị vẽ lại mỗi khung không (mỗi lần blur ~1,6 ms CPU shell, Ghi chú T6 Mốc 1). Nếu có thì đây là nguyên nhân chính, sửa ở lõi bằng nhánh riêng.
4. Không đạt cả ba thì dừng mốc, đem số đo về chủ dự án chốt lại Q4 (ví dụ sóng tĩnh).

### Ghi chú T3: MPRIS lệch chuẩn phải chịu được

| Dữ liệu thật | Xử lý |
|---|---|
| `xesam:artist` là `s` thay vì `as` (một số trình duyệt, `mpris-proxy`) | Nhận cả hai, nhiều nghệ sĩ nối bằng ", " |
| `mpris:length` là `x`, `t`, `i` hoặc `d`; thiếu; bằng 0 | Đổi về ms; thiếu hoặc ≤ 0 → không biết độ dài: ẩn thanh tiến độ, tắt tua |
| `mpris:trackid` thiếu hoặc là `/org/mpris/MediaPlayer2/TrackList/NoTrack` | Không gọi `SetPosition` (cần trackid), tua bằng `Seek` tương đối |
| `title` rỗng | Dùng tên file từ `xesam:url`, không có thì "Không rõ tên bài" |
| `Rate` thiếu hoặc 0 | Coi là 1,0 khi `Playing` |
| `Position` lớn hơn độ dài | Kẹp về độ dài |
| `PlaybackStatus` lạ | Coi là `stopped`, ghi log debug |
| Chuỗi rất dài (tên bài 10 KB) | Cắt 512 ký tự trước khi vào state và giao thức |

- Kết quả T3: `mpris.rs` đạt **96,54%** dòng (`cargo llvm-cov`), 7 test `glib::Variant` phủ đủ mọi hàng lệch chuẩn và bản vá `PropertiesChanged` từng phần.

### Ghi chú T4: các test bắt buộc của `MediaState`

- Một player `Playing` → activity on, `media.state` có đủ trường.
- Hai player: B chuyển `Playing` sau A → B là chính; B `Paused` → vẫn là B (không nhảy về A đang Paused); A `Playing` lại → A.
- Player chính biến mất khi player khác đang `Playing` → chuyển sang player đó, activity giữ nguyên (không off rồi on).
- `playerctld` không bao giờ là player chính.
- `Paused` → activity off; `Stopped` → off; mất hết player → off và `media.state player: null`.
- `Seeked` cập nhật `position_ms` và `at_ms`; đổi `Rate` cập nhật mốc ngoại suy.
- Đổi `trackid` khi ảnh cũ đang tải → `CancelArt` rồi `FetchArt` mới; ảnh cũ tải xong muộn → bị bỏ.
- Cùng URL ảnh cho bài mới (album) → không tải lại.
- Thuộc tính đổi nhưng giá trị như cũ → 0 tin ra.

- Kết quả T4: `state.rs` đạt **94,18%** dòng (`cargo llvm-cov`), 11 test phủ đủ 9 kịch bản Q1/Q2/ảnh bìa/khử trùng lặp `at_ms`.

### Ghi chú T5, T6, T10 (kết quả lõi Rust)

- **T5 (`service.rs` + `test_player.rs`):** `service.rs` đạt **82,67%** dòng (`test_player.rs` **95,59%**). 2 test tích hợp trên `gio::TestDBus` qua `DBusConnection::for_address_future` kiểm chứng: discovery, `PropertiesChanged`, `Seeked`, `refresh_position`, đổi player chính và thoái lui khi player thoát, lệnh `PlayPause`/`SetPosition`/`SetShuffle`, timeout **2000 ms** với player treo (chỉ log `Debug`, không chứa `error`/`failed`), và drop dọn sạch 100% `SignalSubscription`.
- **T6 (`art.rs`):** đạt **85,35%** dòng (`cargo llvm-cov`), 5 test: tên SHA-256 ổn định, xoá cũ nhất khi vượt 64 file, `file://` đọc thẳng không chép vào cache, từ chối > 4 MiB / ảnh hỏng / scheme lạ / huỷ qua `gio::Cancellable`, cache hit `https://`.
- **T10 (`gesture.rs`):** đạt **97,78%** dòng (`cargo llvm-cov`), 3 test phủ bánh xe 1 nấc, ngưỡng vuốt ngang 40 px + khoá 600 ms, và bỏ qua không khoá khi `!can_next`/`!can_prev`. Phần nối `gtk::EventControllerScroll` gắn trong các view T7–T9.

### Ghi chú T7–T9: giao diện GTK4 (cô lập `.nusa-media`, không dùng `gtk::Button`)

- **T7 (`view/collapsed.rs`):** Dựng `ArtWidget` (`21 × 21`, `radius_ratio = 0.24`) + `WaveWidget` 3 cột (`10 × 10`, `margin_end = 4`). Kiểm chứng trên Broadway `:12` với player MPRIS giả: ở `232 × 34` ảnh cách trái `6 px`, sóng cách phải `14 px`; ở `300 × 32` (ghép thanh) ảnh cách trái `5 px`, sóng cách phải `13 px`. Timer sóng 4 fps (`250 ms`) chỉ chạy khi `Playing && collapsed_active && visible`; về mức nghỉ `[0.25, 0.35, 0.25]` (0 timer) khi `Paused`/ẩn.
- **T8 (`view/parts.rs` + `view/music.rs`):** Màn nhạc `365 × 193` dựng theo `music.py::_full_player` (bỏ HQ badge, nút lời và nút loa); thanh tiến độ `267 × 6` dùng `GestureDrag` tua chính xác (`SetPosition = 100000 ms` so với kỳ vọng `100000 ms`); timer `1 Hz` chỉ chạy khi `music_active && Playing && visible`; trạng thái trống `"Không có gì đang phát"` hiển thị đầy đủ trên Broadway `:12` với các nút làm mờ.
- **T9 (`view/home_slot.rs`):** Ô `HomeSlot::Media` (`224 × 146`) dựng theo `home.py::_media`, không đè vạch chia `x = 224`; bấm ảnh bìa `85 × 85` ở `(12, 38)` chuyển sang `View::Music` qua `Ports::select`. `cargo test --locked` 233/233 đạt, `clippy --all-targets -- -D warnings` sạch, `tools/coverage.sh` tổng crate đạt **85,35%** (`feature/media/` **83,73%** gồm `test_player.rs`, **83,08%** không gồm `test_player.rs`; `parts.rs` 87,12%, `home_slot.rs` 78,66%, `collapsed.rs` 49,53%, `music.rs` 36,74% không cần GTK init).

### Ghi chú T11: các check headless

- Kết quả: `node --test tests/unit` **36/36** đạt (7 test `media.test.mjs`, kiểm xác thực không rò rỉ `title`/`artist` trên `info`+); `tests/headless/run.sh` **59/59** check đạt với **0** `CRITICAL`/`JS ERROR`/`JS WARNING` (hiện thu gọn `25,7 ms`, ẩn khi `Paused` `1002,7 ms`, ẩn khi thoát `1001,9 ms`, tua màn nhạc sai số `0 ms`, cuộn thu gọn `1` lệnh `Next` với khoá `600 ms`, respawn sau `kill -9` `1340,7 ms`, 20 vòng bật/tắt `enable->pinned` trung vị `192,7 ms`, `disable->clean` trung vị `30,9 ms`); `tools/feature-scope.sh media main` = 0 lỗi.

| Check | Đạt khi |
|---|---|
| Player giả `Playing` khi notch ẩn | Notch hiện dạng thu gọn, có ảnh bìa (file:// trong harness) và sóng chạy |
| `Paused` | Sóng dừng ngay (0 timer), notch ẩn sau `hide-delay` ±50 ms |
| Đổi bài liên tiếp (Stopped 300 ms rồi Playing) | Notch không ẩn giữa chừng, tên bài mới |
| Player thoát khỏi bus khi đang phát | Notch ẩn sau `hide-delay`, `media.state player: null` |
| Hai player | Đúng luật Q1 |
| Mở home | Ô Media có tên bài; bấm ảnh bìa → `view = music` |
| Bấm phát/tiến/lùi/tua trên màn nhạc | Player giả nhận đúng lệnh và đúng vị trí tua ±1 s |
| Cuộn trên notch thu gọn | Một lần `Next`, khoá 600 ms đúng |
| Activity khi fullscreen | Không hiện, thoát fullscreen thì hiện (luật nền chung, kiểm lại với media thật) |
| `kill -9` tiến trình khi đang phát | Respawn, thu gọn hiện lại ≤ 2 s, extension nhận lại `media.state` |
| Bật/tắt 20 lần khi đang phát | 0 CRITICAL / JS ERROR / JS WARNING, không sót actor, signal, timer, subscription D-Bus |

### Ghi chú T12: checklist phiên thật

Máy đích có sẵn **Firefox** (snap) và **Google Chrome**. Spotify chưa cài: kiểm bằng Spotify web trên trình duyệt; bản cài thì chỉ kiểm nếu chủ dự án cài.

- YouTube và Spotify web trên Firefox, trên Chrome: thu gọn tự hiện, ảnh bìa đúng, điều khiển và tua chạy.
- Hai tab cùng phát rồi dừng lần lượt: đúng Q1.
- Điện thoại Bluetooth qua `mpris-proxy` (đang chạy trên máy): hiện được, nút không hỗ trợ thì mờ.
- Cuộn bánh xe chuột và vuốt touchpad trên notch đổi đúng một bài.
- Đang phát, mở video fullscreen: notch không hiện; thoát ra thì hiện.
- Đang phát, overview: notch ẩn; đóng overview thì hiện lại.
- Đăng xuất/đăng nhập khi trình duyệt còn mở: notch nhận lại player.
- Không có nhạc: notch hành xử y như Mốc 1 (không tự hiện, không timer).

## 8. Tiêu chí đạt mốc

1. T0–T12 đều ✅, mỗi việc có Ghi chú với số đo thật.
2. `make test` đạt trên máy chủ dự án, kể cả headless hai lượt.
3. Coverage: ≥ 80% cho `feature/media/`; ≥ 90% cho `protocol.rs`, `state.rs`; ≥ 95% cho `mpris.rs`, `gesture.rs`.
4. Ngân sách `decisions.md` đạt ở 144 Hz và 60 Hz, đặc biệt dòng "Đang phát nhạc, notch thu gọn" và "Tiến trình Rust nhàn rỗi" (khi không có nhạc).
5. `tools/feature-scope.sh media main` = 0 lỗi; merge vào `main` 0 xung đột với `m3-system`, `m4-clipboard` nếu chúng đang mở.
6. Checklist phiên thật (Ghi chú T12) được chủ dự án đánh dấu đủ.
7. `media.state` / `media.control` trong `docs/protocol.md` khớp code (test T1 đọc mẫu JSON từ chính tài liệu, hoặc có test so khớp).

## 9. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Sóng nhạc vượt ngân sách CPU (S13: +1,7 điểm ở 8 khung/giây trong spike) | T2 đo **trước** mọi việc khác, có thứ tự cách giảm và điểm dừng ở Ghi chú T2 |
| Trình duyệt bắn `PropertiesChanged` dồn dập (mỗi lần tua, mỗi quảng cáo YouTube) | `state.rs` chỉ phát khi giá trị đổi (test T4); vẽ lại chỉ khi state đổi |
| Player treo, không trả lời D-Bus | Mọi lời gọi có timeout 2 s và chạy bất đồng bộ trên main loop, không bao giờ chặn vẽ (test T5) |
| Ảnh bìa https: chậm, to, hoặc định dạng `gdk::Texture` không đọc được (WebP) | Giới hạn 4 MiB / 5 s, huỷ khi đổi bài, lỗi giải mã → ảnh mặc định. Ghi định dạng thật gặp ở T12 |
| Cache ảnh phình to | Giới hạn 64 file, `make uninstall` đã xoá `~/.local/share/nusa-island` nhưng **chưa** xoá `~/.cache/nusa-island`: báo lõi thêm vào uninstall (nhánh lõi riêng, cùng lúc B2/B3) |
| Lộ tên bài qua log journal | Chỉ log ở mức `debug` (Ghi chú T1), test T11 kiểm |
| Nền chung thiếu port đổi màn hoặc thiếu chỗ cho vùng thu gọn | B2 kiểm trước; thiếu thứ khác thì sửa lõi bằng nhánh riêng, không sửa trong `m2-media` |
| `gio::TestDBus` không chạy trong môi trường CI/sandbox | Đánh dấu test bus là `#[ignore]` khi không có `dbus-daemon`, `make test` vẫn chạy chúng (headless đã có `dbus-run-session`) |

## 10. Sau mốc này

- Mốc 5 (lock screen) bắt đầu được: dùng `media.state`, `media.control` và đường dẫn ảnh cache, chỉ sửa `lockscreen.js`.
- Mốc 3 viết màn `music-output` (chọn loa) như một màn của feature `system`, mở từ màn nhạc qua port đổi màn. Nút loa trên màn nhạc thêm lúc đó, theo thoả thuận giữa hai mốc ghi trong `milestone-3-plan.md`.
- Lời bài hát và sóng nhạc thật: xếp lại ở 6+ nếu có nguồn phù hợp.
