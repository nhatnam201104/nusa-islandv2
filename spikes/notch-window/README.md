# Spike notch-window: S10 (ghim cửa sổ) + S11 (click xuyên) + dời đồng hồ

Môi trường: GNOME Shell 50.1 / Mutter 18, Wayland. Đây là code thử, không phải code sản phẩm.

**Câu hỏi**
- **S10:** extension có nhận diện chắc chắn cửa sổ GTK4 của client, đặt nó đè lên top bar, ghim trên mọi workspace, ẩn khỏi overview/Alt-Tab/dock và giữ được vị trí đó không?
- **S11:** phần trong suốt quanh notch có cho click xuyên xuống dưới không, và đổi vùng nhận click khi mở/đóng có trễ không?

## Cách chạy

```sh
./run-headless.sh                    # kịch bản tự động, 1920x1080@144 → ./out
NUSA_REFRESH=60 ./run-headless.sh out-60
# Chạy kèm extension thật của người dùng và cài đặt dconf của chúng (vẫn trong sandbox):
NUSA_EXTRA_UUIDS="liquid-glass@thinkingcoding1231.gmail.com hidetopbar@mathieu.bidon.ca" \
  NUSA_DCONF_FILE=live.ini ./run-headless.sh out-dock-lg-144
./install-live.sh                    # cài vào phiên thật (cần đăng xuất/đăng nhập lại)
./uninstall-live.sh                  # gỡ khỏi phiên thật
```

`run-headless.sh` chạy `gnome-shell --headless` trong `dbus-run-session` với `XDG_CONFIG_HOME`/`DATA`/`CACHE`/`STATE`/`RUNTIME_DIR` trỏ vào thư mục tạm, nên không đụng tới phiên và dconf thật. Phải tách cả `XDG_RUNTIME_DIR`, vì gnome-shell tạo `$XDG_RUNTIME_DIR/gnome-shell-disable-extensions` lúc khởi động. File đó mà sót lại ở runtime dir thật thì khi gnome-shell thật crash, systemd sẽ tắt mọi extension của bạn.

## Giao diện theo video tham khảo (2026-12-05)

Người dùng yêu cầu giao diện và chuyển động giống video `docs/notchnook-pro-20261104.mp4`, kể cả thanh tab nổi. Đã chốt: làm mọi màn có trong video, **1 pt Mac = 1 px GNOME** (scale 1.0), kính ở đáy là **blur + gradient**. Bố cục, kích thước, vị trí và thời gian animation lấy từ video. Chữ, ảnh bìa, icon và dữ liệu đều tự làm (icon Adwaita symbolic, ảnh bìa vẽ bằng Gsk), không lấy asset hay chuỗi của bản gốc.

**Đo từ video.** Video 1600 px ngang = màn 1470 pt (MacBook Air 13"), nên 1 pt = 1,088 px video. Thước là cap height chữ "Finder" 13 pt (10 px video). Mép trên màn hình ở y = 6 px video. Mọi số đo nằm trong `extension/nook/metrics.py`, ghi rõ khung hình nguồn.

| Màn (`tab <tên>`) | Panel (pt) | Khung video |
|---|---|---|
| thu gọn | 232 × 34, tai 9, góc 11 | 0,0 s |
| `home` | 1050 × 146 | 2,5 s |
| `music` / `music-output` | 365 × 193 / 365 × 371 | 4,5 s / 7,0 s |
| `music-lyrics` / `music-lyrics-full` | 574 × 195 | 10,0 s / 12,4 s |
| `calendar` | 500 × 248 | 15,5 s |
| `tray` | 449 × 122 | 17,4 s |
| `prompter` / `prompter-voice` | 571 × 253 | 18,5 s / 21,5 s |
| `ai`, `files` | 500 × 180 (giữ chỗ) | video không mở hai tab này |

Panel mở rộng có tai lõm 13 nối vào mép trên, góc dưới 24, dải kính cao 85 ở đáy. Thanh tab là viên nang cao 27, cách panel 10, icon cách nhau 26,5. Animation dùng spring (response 0,38 s, damping 0,92): video đạt 63% bề rộng sau 133 ms, 92% sau 200 ms, ổn định sau 400 ms.

**Cấu trúc client** (`extension/nook/`): `metrics.py` (số đo), `shape.py` (đường viền + kính, vẽ bằng `Gsk.Path`), `stage.py` (container tự viết: spring, mặt nạ theo hình notch, mờ dần giữa các màn, đặt thanh tab), `views/` (mỗi màn một `Gtk.Fixed` đặt phần tử theo toạ độ pt), `tabbar.py`, `window.py` (input region, lệnh stdin), `region.py`, `geom.py`, `art.py`, `fake.py`, `theme.py`.

**Kính.** Client in `glass X Y W H R` / `glass none` ra stdout khi được spawn với `--glass`. Extension (`glass.js`) đặt `Shell.BlurEffect` chế độ BACKGROUND vào một layer nằm ngay dưới layer notch và trên `panelBox`. Góc bo dưới được xấp xỉ bằng 4 dải ngang (xem bài học 12).

```sh
NUSA_SPIKE_DEMO=1 ./run-headless.sh out-nook   # chụp mọi màn + 8 khung lúc mở → out-nook/*.png
./demo-live.sh calendar                        # phiên thật: mở một màn
./demo-live.sh cycle 3                         # phiên thật: lần lượt mọi màn, mỗi màn 3 s
./demo-live.sh reload                          # nạp lại code client (không cần đăng xuất)
```

Trên phiên thật, click vào notch thu gọn để mở màn chính, click icon trên thanh tab để đổi màn. Rời chuột khỏi notch 0,4 s thì tự thu gọn (chỉ khi mở bằng chuột). Trong Music: nút loa mở bảng chọn đầu ra, nút danh sách mở lyrics, nút phóng to mở lyrics toàn khung. Trong Prompter: nút Cuộn/Giọng đổi chế độ.

## Cơ chế đã chốt

| Bước | Cách làm | Lý do |
|---|---|---|
| Spawn và nhận diện | `Meta.WaylandClient.new_subprocess()` + `owns_window()`, rồi **`launcher.close()` ngay sau spawn** | Nhận diện theo kết nối Wayland, app khác không giả mạo được. Không `close()` thì launcher giữ fd socket của client, client chết mà Mutter không biết, cửa sổ vẫn được quản lý (đã gặp trong spike) |
| Đè lên top bar | Một `Clutter.Actor` làm **layer riêng**, chèn vào `uiGroup` ngay trên `panelBox`. Window actor được nhận vào layer **ngay trong `window-created`, lúc actor chưa map** | `make_above` chỉ xếp trong `window_group`, mà panel nằm trên cả nhóm đó. Mutter hạ window actor xuống đáy *actor cha* mỗi lần restack. Cha là layer chỉ có notch thì việc hạ đó vô hại, không cần guard |
| Thuộc tính cửa sổ | `set_type(DOCK)`, `hide_from_window_list()`, `stick()`, `make_above()`, `move_frame(true, x, 0)` | Overview và Alt-Tab lọc theo `skip_taskbar`. DOCK ra khỏi tab list của Mutter. `move_frame` đặt được y = 0 |
| Ẩn/hiện | Bật/tắt `layer.visible` theo các lý do: overview (`showing`/`hidden`), fullscreen (`in-fullscreen-changed` + `monitor.inFullscreen`), khoá máy (`sessionMode.isLocked` / `screenShield.active`) | Layer nằm trên `screenShieldGroup` nên không tự ẩn khi khoá máy |
| Click xuyên (S11) | Client đặt input region của surface đúng bằng hình notch, áp lại mỗi lần `GdkSurface::layout` | Pick của Mutter tôn trọng input region của surface |
| Tắt extension | Ẩn layer → kill client → chờ `child-removed` → destroy layer ở lượt idle sau. Fallback 2 s: trả actor (đã unmap) về `window_group` | Xem các bẫy bên dưới |
| Client crash | Respawn sau 1 s, tối đa 5 lần. Cửa sổ mới được nhận vào layer từ `window-created` như lần đầu | |
| Giữ layer trên thanh | Nghe `uiGroup` `child-added`, nếu layer đang dưới `panelBox` thì `set_child_above_sibling(layer, panelBox)` | `hidetopbar` gắn lại `panelBox` bằng `removeChrome` + `addChrome`, đưa nó lên đỉnh `uiGroup` |
| Ghép vào thanh (`panelDock.js`) | Chỗ giữ chỗ `St.Widget` rộng 236 px trong `_centerBox`. Thanh lộ ra quá 50% (`panelBox.y`) thì sang chế độ **docked**: client nhận `dock W H` và vẽ viên nang W×H, extension dịch layer bằng `translation_x/y` cho khớp chỗ giữ chỗ và lề trên của `liquid-glass`. Thanh ẩn thì client nhận `edge` | Dịch bằng translation là việc của compositor, không cần client vẽ lại. Mutter tính transform của actor khi chuyển toạ độ con trỏ, nên click vẫn trúng (đã đo bằng con trỏ ảo) |
| Hình học `liquid-glass` | Đọc GSettings của nó từ `schemas/` trong thư mục extension: viên nang có khi `top-bar-style` khác `off`, nằm ở `y = top-bar-margin-top` (0 nếu `top-bar-attach-to-edge`), cao `chiều cao panel − margin-top − margin-bottom` | Khớp với `topBarManager._sync()` của `liquid-glass`. Không có `liquid-glass` thì viên nang cao bằng panel |

### Bẫy đã gặp (bắt buộc tránh trong code thật)

1. **`remove_child` một window actor đang map** → `GLib-CRITICAL g_hash_table_iter_next` từ Clutter (lặp hash table bị sửa giữa chừng). Chỉ chuyển actor khi nó chưa map (lúc `window-created`) hoặc đã unmap (layer đang ẩn).
2. **Destroy layer ngay trong signal `destroy` của window actor** → gnome-shell **abort** (`clutter_actor_destroy_all_children: assertion failed`). Trên Wayland, shell abort là mất phiên. Chỉ destroy layer khi đã rỗng, và làm ở lượt idle sau.
3. **Không `launcher.close()`** → client chết nhưng cửa sổ vẫn được quản lý, teardown treo.
4. **Đừng gọi `get_exit_status()` khi tiến trình chết vì signal** (GIO-CRITICAL). Kiểm `get_if_exited()` trước.

### Bài học từ phiên thật (2026-12-05)

Headless đạt hết, nhưng phiên thật lộ ra các lỗi sau. Gốc chung: **sandbox headless không có theme GTK và extension của người dùng**, nên không thấy được tương tác với chúng.

5. **Khối xám 480×160 quanh notch.** `~/.config/gtk-4.0/gtk.css` (theme MacTahoe-Dark) tô `.background` bằng màu nền, và màu đặc khi `:backdrop`. Mọi `GtkWindow` đều có class `.background`, cửa sổ notch không bao giờ nhận focus nên luôn ở `:backdrop`. CSS người dùng nạp ở mức **USER (800)**, thắng mọi selector của app ở mức APPLICATION (600), kể cả `background: none`. Sửa: `window.remove_css_class("background")` và nạp CSS của app ở `PRIORITY_USER + 1`.
6. **Thanh đè lên notch.** `hidetopbar` gọi `removeChrome(panelBox)` + `addChrome(panelBox)`, mà `addChrome` thêm actor vào **đỉnh** `uiGroup`. Spike chỉ chèn layer trên `panelBox` một lần, nên tuỳ thứ tự bật extension lúc đăng nhập (hoặc khi `hidetopbar` được bật lại) mà thanh nằm trên notch. Sửa: nghe `uiGroup` `child-added` và đẩy layer lên lại. Kịch bản headless có đếm `notchBelowPanel` nhưng không có bước nào gắn lại `panelBox`, nên không bắt được.
7. **Giữa thanh trống sau khi dời đồng hồ.** Với `liquid-glass` kiểu `center`, viên nang co theo nội dung, nên các icon bên phải lấn vào đúng chỗ notch. Phải đặt chỗ giữ chỗ trong `_centerBox`.
8. **`notify::allocation` không bắn lại nếu box không đổi.** Panel ẩn rồi hiện lại (sau fullscreen) thì actor mất allocation, layout lại ra đúng box cũ, nên không có signal và notch kẹt ở chế độ `edge`. Sửa: khi chưa có allocation thì hẹn một later `BEFORE_REDRAW` và gọi `get_allocation_box()` trong đó để ép layout.
9. **Thiết bị input ảo (`create_virtual_device`) được thêm bất đồng bộ.** Sự kiện gửi ngay sau khi tạo bị rơi mà không báo lỗi. Chờ khoảng 300 ms trước khi gửi.
10. **Mô phỏng phải giống thao tác thật.** Kéo thanh xuống bằng tay khi con trỏ đang ở giữa màn hình thì `hidetopbar` ẩn thanh ngay (con trỏ ngoài vùng thanh). Kịch bản giờ đưa chuột lên mép trên và đẩy vào pressure barrier của `hidetopbar`, như người dùng thật.

11. **PyGObject: không dùng giá trị trả về của `init()` trên struct Graphene/Gsk.** `Gsk.RoundedRect().init_from_rect(r, 3)` trả về đối tượng có bounds rác (bản sao tạm), nên mọi clip bo góc và `add_rounded_rect` biến mất mà **không báo lỗi**. Phải init tại chỗ rồi dùng chính đối tượng (`nook/geom.py`). Bắt được nhờ so ảnh headless với video, không phải nhờ log.
12. **`Shell.BlurEffect` chế độ BACKGROUND không nên bọc trong effect offscreen** (suy luận từ cách nó đọc framebuffer ngay sau actor, **chưa thử**): thêm shader cắt góc kiểu offscreen thì nó sẽ đọc FBO của effect đó thay vì màn hình. Spike tránh hẳn: góc bo được xấp xỉ bằng các dải ngang thu hẹp theo cung.
13. **`Gtk.Fixed` cấp cho con kích thước tự nhiên** (lớn nhất giữa size request và natural size). Một `Fixed` con với `overflow: hidden` không cắt được label dài. Phải giới hạn ngay ở label (`set_lines` + ellipsize).
14. **Lần vẽ đầu của màn Nook mất ~150 ms trên headless** (render CPU, dựng cache glyph/path). Lần mở sau mất 8 ms. Các màn được dựng sẵn ở idle, hình đích và input region đổi trước khi dựng nội dung.

**Quy tắc rút ra:** mọi spike UI phải chạy headless **hai lần**: một lần sạch, một lần kèm theme GTK và extension của người dùng (`NUSA_EXTRA_UUIDS` + `NUSA_DCONF_FILE`). Sau đó mới kiểm trên phiên thật.

## Kết quả headless (2026-12-05)

12 bước × 144 Hz và 60 Hz, cộng 5 lần chạy lặp ở 144 Hz: **0 CRITICAL / 0 ERROR**, 0 khung hình notch nằm dưới panel hoặc ra ngoài layer.

| Bước | Notch hiện | Click ở pill | Click ở vùng trong suốt (thu gọn) |
|---|---|---|---|
| Sẵn sàng, mở cửa sổ khác, đổi workspace, mở thêm cửa sổ | ✅ | notch | xuyên xuống desktop |
| Cửa sổ khác fullscreen | ẩn (lý do `fullscreen`) | cửa sổ fullscreen | cửa sổ fullscreen |
| Overview | ẩn (lý do `overview`) | panel | overview |
| Mở rộng notch | ✅ | notch | **notch** (input region đã mở rộng) |
| Client bị kill → respawn | ✅ (cửa sổ mới, vẫn ghim đúng) | notch | xuyên xuống desktop |
| Tắt (teardown) | layer đã gỡ khỏi `uiGroup`, cửa sổ notch không còn được quản lý | | |

Đổi input region: **1 khung** (≈ 2,2 ms) cho cả mở rộng lẫn thu gọn, ở cả 144 Hz và 60 Hz.

Đồng hồ được dời từ `_centerBox` sang cuối `_rightBox` và trả về đúng vị trí cũ khi tắt.

### Ghép vào thanh (2026-12-05)

Bước 12–16: gắn lại `panelBox` như `hidetopbar`, ẩn thanh, hiện thanh, click thật bằng con trỏ ảo vào notch đã ghép, thu gọn. Chạy ở 3 cấu hình: sạch @144 Hz, kèm `liquid-glass` + `hidetopbar` (cài đặt thật) @144 Hz và @60 Hz. Cả 3: **0 CRITICAL / 0 JS ERROR**, layer luôn trên panel, teardown sạch.

| Cấu hình | Thanh hiện bằng | Viên nang | Dịch layer | Click vào notch đã ghép |
|---|---|---|---|---|
| Sạch @144 | tự trượt (không có `hidetopbar`) | 220×32 | [0, 0] | ✅ 1 khung |
| `liquid-glass` + `hidetopbar` @144 | đẩy chuột vào mép trên | 220×32 (panel 38 − 3 − 3) | [0, 3] | ✅ 1 khung |
| `liquid-glass` + `hidetopbar` @60 | đẩy chuột vào mép trên | 220×32 | [0, 3] | ✅ 1 khung |

## Checklist trên phiên thật (sau `./install-live.sh` và đăng nhập lại)

- [x] Notch đen ở giữa mép trên màn hình chính, đè lên top bar *(ảnh chụp 2026-12-05)*
- [ ] Đồng hồ nằm ở góc phải *(chưa thấy: `hidetopbar` đang ẩn panel lúc chụp)*
- [ ] Click vào notch: mở rộng / thu gọn
- [ ] Click vào vùng ngay dưới và cạnh notch (khi thu gọn): trúng cửa sổ/desktop bên dưới
- [ ] Super (overview): notch ẩn, đóng overview thì hiện lại
- [ ] Video YouTube fullscreen (F11 hoặc nút fullscreen): notch ẩn
- [ ] Super+L: **không thấy notch trên màn hình khoá**. Mở khoá thì notch hiện lại
- [ ] Alt-Tab và dash-to-dock: không có mục/icon nào cho notch
- [ ] `tiling-assistant`: kéo cửa sổ lên mép trên, notch không bị xếp ô
- [ ] `hidetopbar`: khi panel ẩn, notch vẫn ở mép trên. Rê chuột lên mép trên vẫn gọi panel ra được
- [ ] Thanh trượt xuống: notch đổi thành viên nang nằm giữa viên nang kính, icon bên phải không lấn vào notch
- [ ] Thanh trượt lên: notch về lại dạng dính mép trên, không giật
- [x] Không còn khối xám quanh notch (theme MacTahoe-Dark)
- [x] `liquid-glass` / `blur-my-shell`: notch không bị phủ kính/blur *(thu gọn và mở màn Nook)*
- [ ] Cắm/rút DP-2: notch về đúng giữa màn hình chính
- [x] `gnome-extensions disable nusa-island-spike@nhatnam201104.github.io`: notch biến mất, không treo, `enable` lại chạy bình thường
- [ ] … đồng hồ về giữa sau khi disable *(chưa thấy, cùng lý do `hidetopbar`)*
- [x] Log: `journalctl -b /usr/bin/gnome-shell -g 'nusa-spike|CRITICAL'`: 0 CRITICAL, 0 JS ERROR từ lúc đăng nhập, qua disable/enable và nạp lại client

## Đo trên phiên thật (2026-12-05)

`./measure-live.py [giây] [số mẫu]` in CPU của gnome-shell và client (từ `/proc/<pid>/stat`) cùng thời gian GPU render (DRM fdinfo `drm-engine-render`, không cần root). Hai lệnh stdin chỉ dùng để đo: `bars on|off` (sóng nhạc ở dạng thu gọn) và `glass on|off` (lớp kính).

| Trạng thái (3 × 10 s, trừ khi ghi khác) | CPU gnome-shell | CPU client | Ghi chú |
|---|---|---|---|
| Spike tắt (nền) | 6,03% | — | Nền cao hơn 0,4% ở tài liệu 02 do extension khác + terminal đang vẽ |
| Thu gọn, sóng nhạc chạy | 7,90–8,03% | 1,57% | Sóng nhạc 8 Hz: shell **+1,7 điểm** |
| Thu gọn, sóng nhạc tắt | 6,17% | 0,03% | **+0,14 điểm**: đạt ngân sách +0,3 |
| Mở màn Nook, có / không kính (xen kẽ 2 vòng × 3 × 5 s) | 4,9–5,1% / 4,7–5,0% | 0% | GPU shell ≈0,4% cả hai: kính đứng yên không tốn |
| 10 chu kỳ mở/đóng trong 16 s, có kính (2 lần) | 41,0% / 41,1% | 15,3% / 15,5% | GPU shell 26% / 39% |
| 10 chu kỳ mở/đóng trong 16 s, không kính (2 lần) | 30,1% / 28,2% | 17,9% / 21,3% | GPU shell 22% / 31% |

Kết luận: S13 là do sóng nhạc vẽ lại liên tục, không phải do cơ chế ghim. S12: kính chỉ tốn khi animation (JS dời 4 dải blur mỗi khung), nên bản thật chỉ hiện kính khi panel đã đứng yên. GPU luôn ở Intel (`0000:00:02.0`), client không mở GPU NVIDIA. Chưa đo được khung rớt trên phiên thật (cần Sysprof).
