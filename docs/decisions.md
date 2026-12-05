# Quyết định kiến trúc

Môi trường đích: Ubuntu 26.04, GNOME Shell 50.1 (Mutter 18, Wayland). Laptop eDP-1 1920×1080 @ 144 Hz + màn ngoài DP-2 @ 60 Hz, GPU hybrid Intel + NVIDIA (shell render trên Intel).

## Đã chốt (2026-12-05)

| # | Chủ đề | Quyết định |
|---|---|---|
| 1 | Kiến trúc UI | **Client overlay**: notch là cửa sổ GTK4 do extension ghim. Lock screen và theo dõi clipboard vẫn nằm trong extension (St), vì client window không làm được hai việc này |
| 2 | Nhóm tính năng ưu tiên | Media → Hệ thống/OSD → Clipboard → Lock screen |
| 3 | Vị trí | Notch ở giữa mép trên. Đồng hồ (`dateMenu`) dời sang khu bên phải top bar, trả về chỗ cũ khi tắt extension |
| 4 | Ngôn ngữ | Rust cho cả giao diện (gtk4-rs, libadwaita) lẫn dịch vụ nền |
| 5 | Phân phối | Chỉ cài cục bộ, không phát hành lên extensions.gnome.org. Phải cài lại được trên máy khác: `make install` / `make uninstall` / `make backup` / `make restore` |
| 6 | Cấu trúc tiến trình | Giao diện + dịch vụ nền **gộp chung một tiến trình Rust**. Extension spawn tiến trình này bằng `Meta.WaylandClient.new_subprocess` (kết quả S10) và khởi động lại khi crash |
| 7 | Overview | Notch **ẩn** khi overview mở |

## Lộ trình

| Mốc | Nội dung |
|---|---|
| 1 | Khung vỏ: ghim cửa sổ, dời đồng hồ, mở/đóng, ẩn khi overview/fullscreen/khoá máy, bộ đo ngân sách hiệu năng. Cơ chế ghim theo [`spikes/notch-window`](../spikes/notch-window/README.md), kể cả các bẫy đã gặp |
| 2 | Media (MPRIS, ảnh bìa, điều khiển, cuộn đổi bài) |
| 3 | Hệ thống & OSD (volume/brightness, pin, Bluetooth, mixer từng app) |
| 4 | Clipboard (watcher trong extension, lưu SQLite trong tiến trình Rust) |
| 5 | Lock screen (St trong extension, chỉ media/timer, không lộ clipboard) |
| 6+ | AI agents, năng suất, file, thời tiết…: sắp xếp khi tới |

## Ngân sách hiệu năng (Mốc 1, hàng rào hồi quy cho mọi mốc sau)

| Chỉ số | Ngưỡng |
|---|---|
| CPU gnome-shell lúc notch đóng, nhàn rỗi (mẫu 60 s) | tăng ≤ +0,3 điểm % so với nền |
| Wakeup lúc nhàn rỗi | ≤ 1 lần/giây |
| Animation mở/đóng (20 chu kỳ) | 0 khung rớt ở 144 Hz (p99 ≤ 6,9 ms) và 60 Hz (p99 ≤ 16,7 ms) |
| RSS gnome-shell tăng thêm | ≤ 15 MiB sau 100 chu kỳ, không tăng dần |
| Bật/tắt extension 20 lần | không sót actor, signal, timer |
| Tiến trình Rust nhàn rỗi | ≤ 0,5% CPU, chỉ vẽ lại khi có damage |

## Spike

| ID | Câu hỏi | Trạng thái |
|---|---|---|
| S10 | Ghim cửa sổ client lên trên top bar, ẩn khỏi overview/Alt-Tab, giữ vị trí khi restack | ✅ Headless đạt (layer riêng trên `panelBox`). Chờ checklist phiên thật, xem [`spikes/notch-window`](../spikes/notch-window/README.md) |
| S11 | Click xuyên vùng trong suốt bằng input region của GTK4 | ✅ Headless đạt: đổi input region trong 1 khung. Chờ phiên thật |
| S12 | Chi phí GPU và xung đột với `liquid-glass` / `blur-my-shell` | Chưa làm |
