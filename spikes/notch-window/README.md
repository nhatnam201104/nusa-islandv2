# Spike notch-window: S10 (ghim cửa sổ) + S11 (click xuyên) + dời đồng hồ

Môi trường: GNOME Shell 50.1 / Mutter 18, Wayland. Đây là code thử, không phải code sản phẩm.

**Câu hỏi**
- **S10:** extension có nhận diện chắc chắn cửa sổ GTK4 của client, đặt nó đè lên top bar, ghim trên mọi workspace, ẩn khỏi overview/Alt-Tab/dock và giữ được vị trí đó không?
- **S11:** phần trong suốt quanh notch có cho click xuyên xuống dưới không, và đổi vùng nhận click khi mở/đóng có trễ không?

## Cách chạy

```sh
./run-headless.sh                    # kịch bản tự động, 1920x1080@144 → ./out
NUSA_REFRESH=60 ./run-headless.sh out-60
./install-live.sh                    # cài vào phiên thật (cần đăng xuất/đăng nhập lại)
./uninstall-live.sh                  # gỡ khỏi phiên thật
```

`run-headless.sh` chạy `gnome-shell --headless` trong `dbus-run-session` với `XDG_CONFIG_HOME`/`DATA`/`CACHE`/`STATE`/`RUNTIME_DIR` trỏ vào thư mục tạm, nên không đụng tới phiên và dconf thật. Phải tách cả `XDG_RUNTIME_DIR`, vì gnome-shell tạo `$XDG_RUNTIME_DIR/gnome-shell-disable-extensions` lúc khởi động. File đó mà sót lại ở runtime dir thật thì khi gnome-shell thật crash, systemd sẽ tắt mọi extension của bạn.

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

### Bẫy đã gặp (bắt buộc tránh trong code thật)

1. **`remove_child` một window actor đang map** → `GLib-CRITICAL g_hash_table_iter_next` từ Clutter (lặp hash table bị sửa giữa chừng). Chỉ chuyển actor khi nó chưa map (lúc `window-created`) hoặc đã unmap (layer đang ẩn).
2. **Destroy layer ngay trong signal `destroy` của window actor** → gnome-shell **abort** (`clutter_actor_destroy_all_children: assertion failed`). Trên Wayland, shell abort là mất phiên. Chỉ destroy layer khi đã rỗng, và làm ở lượt idle sau.
3. **Không `launcher.close()`** → client chết nhưng cửa sổ vẫn được quản lý, teardown treo.
4. **Đừng gọi `get_exit_status()` khi tiến trình chết vì signal** (GIO-CRITICAL). Kiểm `get_if_exited()` trước.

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

## Checklist trên phiên thật (sau `./install-live.sh` và đăng nhập lại)

- [ ] Notch đen ở giữa mép trên màn hình chính, đè lên top bar. Đồng hồ nằm ở góc phải
- [ ] Click vào notch: mở rộng / thu gọn
- [ ] Click vào vùng ngay dưới và cạnh notch (khi thu gọn): trúng cửa sổ/desktop bên dưới
- [ ] Super (overview): notch ẩn, đóng overview thì hiện lại
- [ ] Video YouTube fullscreen (F11 hoặc nút fullscreen): notch ẩn
- [ ] Super+L: **không thấy notch trên màn hình khoá**. Mở khoá thì notch hiện lại
- [ ] Alt-Tab và dash-to-dock: không có mục/icon nào cho notch
- [ ] `tiling-assistant`: kéo cửa sổ lên mép trên, notch không bị xếp ô
- [ ] `hidetopbar`: khi panel ẩn, notch vẫn ở mép trên. Rê chuột lên mép trên vẫn gọi panel ra được
- [ ] `liquid-glass` / `blur-my-shell`: notch không bị phủ kính/blur
- [ ] Cắm/rút DP-2: notch về đúng giữa màn hình chính
- [ ] `gnome-extensions disable nusa-island-spike@nhatnam201104.github.io`: notch biến mất, đồng hồ về giữa, không treo
- [ ] Log: `journalctl -b /usr/bin/gnome-shell -g 'nusa-spike|CRITICAL'`
