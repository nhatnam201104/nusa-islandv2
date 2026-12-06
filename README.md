# Nusa Island

Notch động ở giữa mép trên màn hình cho GNOME Shell 50 (Wayland), dùng trên Ubuntu 26.04.

Trạng thái: **Mốc 4, Mốc 5 & cập nhật hover 2 bước / ẩn mặc định (§5) đã hoàn tất và kiểm thử sạch trên working tree** (sẵn sàng commit khi có lệnh) — đã có Mốc 1 khung vỏ, Nền chung, Mốc 2 (Media / MPRIS), Mốc 3 (Hệ thống & OSD), Mốc 4 (Clipboard SQLite, 100%/90,76%/100% coverage), Mốc 5 (Lock screen `St`), cùng ẩn mặc định khi `ActivityKind::Long` và hover 2 bước chống di chuột nhầm (`285/285` Rust, `76/76` JS unit, `105/105` headless clean + `NUSA_USER_GTK=1`, `21/21` install); chờ đo `make perf` trên phiên thật và Mốc 3b chọn đầu ra âm thanh.

## Kiến trúc

- **Extension GNOME Shell** (JS): spawn và ghim cửa sổ notch lên trên top bar, dời đồng hồ sang phải, phát hiện hover/fullscreen/khoá máy, theo dõi clipboard, thay OSD, phần hiển thị trên lock screen (St).
- **Ứng dụng Rust** (gtk4-rs): một tiến trình gồm giao diện notch và (từ Mốc 2) các dịch vụ nền. Extension spawn nó và nói chuyện qua stdin/stdout, mỗi dòng một JSON.

Chi tiết và các quyết định: [`docs/decisions.md`](docs/decisions.md).

## Cấu trúc repo

| Đường dẫn | Nội dung |
|---|---|
| `docs/` | Quyết định kiến trúc, giao thức (`protocol.md`), hướng dẫn thêm feature (`adding-a-feature.md`), kế hoạch các mốc, ngân sách hiệu năng |
| `crates/nusa-island/` | Tiến trình notch (Rust, GTK4) |
| `extension/` | Extension GNOME Shell `nusa-island@nhatnam201104.github.io` |
| `tests/` | `unit/` (JS thuần), `headless/` (gnome-shell headless), `install/` (cài đặt trong sandbox) |
| `tools/` | Script cài đặt, đo đạc, coverage |
| `spikes/` | Thử nghiệm dùng một lần để trả lời câu hỏi kỹ thuật. Không phải code sản phẩm |

## Cài đặt

Cần GNOME Shell 50 (Wayland), Rust (rustup), và:

```sh
sudo apt install libgtk-4-dev libglib2.0-bin python3
```

```sh
make install     # build release, cài vào ~/.local, bật extension. Đăng xuất rồi đăng nhập lại để nạp
make uninstall   # gỡ hẳn: trả đồng hồ, bỏ khỏi enabled-extensions, xoá file, dữ liệu, cài đặt
make backup      # sao lưu cài đặt + dữ liệu ra ~/nusa-island-backup-<ngày>.tar.gz
make restore BACKUP=~/nusa-island-backup-….tar.gz
make test        # cargo + unit JS + headless (hai phút) + cài đặt trong sandbox
```

Không cần sudo. File được cài: `~/.local/share/gnome-shell/extensions/nusa-island@nhatnam201104.github.io/` và `~/.local/libexec/nusa-island/nusa-island`. Cài đặt nằm ở dconf `/org/gnome/shell/extensions/nusa-island/` (`pressure-threshold`, `hide-delay`, `reveal-cooldown`, `glass`, `home-slots`, …).
