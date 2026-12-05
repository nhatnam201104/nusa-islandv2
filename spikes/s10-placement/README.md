# Spike S10: ghim cửa sổ GTK4 lên trên top bar (GNOME Shell 50.1)

Câu hỏi: extension có nhận diện chắc chắn cửa sổ của client, đặt nó **đè lên top bar**, ghim trên mọi workspace, ẩn khỏi overview/Alt-Tab/dock, và giữ được vị trí đó khi người dùng thao tác không?

## Cách chạy

```sh
./run-headless.sh                 # 1920x1080@144, kết quả trong ./out
NUSA_REFRESH=60 ./run-headless.sh out-60
```

Script chạy một `gnome-shell --headless` riêng trong `dbus-run-session`, với `XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME`/`XDG_STATE_HOME` trỏ vào thư mục tạm. Phiên GNOME thật và dconf thật không bị đụng tới. Extension tự chạy kịch bản, ghi `report.json` + ảnh chụp từng bước rồi script tắt shell.

## Kết quả (2026-12-05, GNOME Shell 50.1, headless 144 Hz và 60 Hz)

| Bước | Notch nằm trên panel? | Click ở pill trúng | Ghi chú |
|---|---|---|---|
| Cửa sổ thường (`make_above`, kể cả type DOCK) | ❌ | đồng hồ của panel | `make_above` chỉ xếp trong `window_group`, mà panel là chrome nằm trên cả nhóm này |
| Chuyển actor sang `uiGroup`, ngay trên `panelBox` | ✅ | notch | |
| …rồi mở một cửa sổ khác, **chưa có guard** | ❌ actor bị đẩy xuống index 0 của `uiGroup` (dưới mọi cửa sổ) | đồng hồ | `sync_actor_stacking` của Mutter hạ mọi window actor xuống đáy actor cha, kể cả actor đã bị chuyển ra ngoài |
| Có guard: đặt lại actor trên `panelBox` mỗi lần `display::restacked` | ✅ ở mọi bước sau | notch | |
| Kích hoạt lại cửa sổ khác, fullscreen/thôi fullscreen, đổi workspace qua lại, mở/đóng overview, mở thêm cửa sổ mới | ✅ | notch | **0 khung hình** notch bị lọt dưới panel (đếm bằng `stage::before-paint`: 252 khung ở 144 Hz, 115 khung ở 60 Hz) |

Thuộc tính cửa sổ sau khi ghim:
- `Meta.WaylandClient.new_subprocess()` + `owns_window()`: nhận diện theo kết nối Wayland, app khác không giả mạo được (không dựa vào app id hay title).
- `move_frame(true, x, 0)` đặt được y = 0 ngay cả với type NORMAL (Mutter không đẩy cửa sổ xuống dưới panel).
- `hide_from_window_list()` → `skip_taskbar = true` → overview và Alt-Tab của shell đều lọc bỏ (`workspace.js`, `altTab.js` lọc theo `skip_taskbar`).
- `set_type(DOCK)` loại cửa sổ khỏi `get_tab_list()` của Mutter. Type DOCK cũng ở lớp cao nên ít khi gây restack.
- `stick()` → hiện trên mọi workspace. `make_above()` → `is_above = true`.
- Vùng trong suốt của surface ARGB không hiện gì (ảnh bước 3).

## Hệ quả cho thiết kế (đưa vào Mốc 1)

1. **Cơ chế ghim chốt như sau:** extension tự spawn client bằng `Meta.WaylandClient.new_subprocess`, set DOCK + `hide_from_window_list` + `stick` + `make_above`, `move_frame` về giữa mép trên, chuyển actor sang `uiGroup` ngay trên `panelBox`, và **bắt buộc** có guard trên `display::restacked`. Vì extension spawn client nên vòng đời tiến trình do extension quản lý (khởi động lại khi crash), không dùng unit systemd riêng cho tiến trình UI.
2. **Fullscreen:** panel tự ẩn nhưng notch thì không. Phải tự ẩn notch khi monitor đang fullscreen (theo `panelBox.visible` hoặc `display::in-fullscreen-changed`).
3. **Overview:** notch vẫn nổi trên overview. Cần quyết ẩn hay giữ.
4. **Lock screen (chưa chạy thử, suy ra từ `layout.js`):** `panelBox` nằm **trên** `screenShieldGroup`, nên notch đặt trên panel sẽ hiện đè lên màn hình khoá và có thể lộ dữ liệu. Phải ẩn actor khi khoá máy. Phần lock screen (Mốc 5) vẽ bằng St riêng. Bước này không chạy trong headless vì `screenShield.lock()` gọi `SetLockedHint` lên phiên logind thật.
5. **Khi disable extension:** trả actor về `global.window_group` trước khi kill client (đã làm trong `disable()`).
6. **Click xuyên vùng trong suốt** chưa xử lý. Hiện cả surface 480×160 đều nhận input, đây là việc của S11.

## Chưa kiểm được trong headless, cần chạy trên phiên thật

- `dash-to-dock` có hiện icon thừa không (shell vẫn gán `window:1` cho cửa sổ notch trong `WindowTracker`, dù overview không hiện nó).
- `tiling-assistant`, `hidetopbar`, `liquid-glass`, `blur-my-shell` có can thiệp không (S12).
- Click chuột thật, đa màn hình (eDP-1 144 Hz + DP-2 60 Hz), cắm/rút DP-2.
