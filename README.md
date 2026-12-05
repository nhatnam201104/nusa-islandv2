# Nusa Island

Notch động ở giữa mép trên màn hình cho GNOME Shell 50 (Wayland), dùng trên Ubuntu 26.04.

Trạng thái: **đang chạy spike trước Mốc 1**. Chưa có gì để cài.

## Kiến trúc

- **Extension GNOME Shell** (JS): spawn và ghim cửa sổ notch lên trên top bar, dời đồng hồ sang phải, phát hiện hover/fullscreen/khoá máy, theo dõi clipboard, thay OSD, phần hiển thị trên lock screen (St).
- **Ứng dụng Rust** (gtk4-rs + libadwaita): một tiến trình gồm giao diện notch và các dịch vụ nền (MPRIS, PipeWire, BlueZ, UPower, lưu clipboard…). Nói chuyện với extension qua D-Bus session bus.

Chi tiết và các quyết định: [`docs/decisions.md`](docs/decisions.md).

## Cấu trúc repo

| Đường dẫn | Nội dung |
|---|---|
| `docs/` | Quyết định kiến trúc, ngân sách hiệu năng |
| `spikes/` | Thử nghiệm dùng một lần để trả lời câu hỏi kỹ thuật. Không phải code sản phẩm |

## Yêu cầu build (từ Mốc 1)

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev
```
