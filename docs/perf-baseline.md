# Nền hiệu năng Mốc 1 (T7)

> Số chính: lần đo 2, 2026-12-05 22:06–22:17 trên phiên thật, bằng `make perf` (`tools/perf/baseline.py all`), lúc nền sạch.
> Báo cáo đầy đủ: `out/perf/20261205-220638/report.json` (không commit, `out/` bị ignore).
> Ngưỡng: [`decisions.md`](decisions.md) mục "Ngân sách hiệu năng", và ngưỡng kính của T6 trong [`milestone-1-plan.md`](milestone-1-plan.md).

**Trạng thái: chưa đạt.** 5/8 ngưỡng đạt, 3 ngưỡng hỏng (xem §3), nên T7 chưa đánh ✅. Mốc 1 đang đóng tạm, xem §9 của kế hoạch.

## 1. Máy và phiên

| | |
|---|---|
| Màn hình đo | eDP-1, 1920×1080 @ 144,003 Hz (màn hình chính). DP-2 60 Hz **chưa đo**, vì bộ đo chỉ đo màn hình chính |
| Extension khác đang bật | ding, tiling-assistant, dash-to-dock, blur-my-shell, liquid-glass, hidetopbar, magic-lamp, user-theme, Battery-Health-Charging, 2 search provider |
| App đang mở | Chỉ terminal (ptyxis) chạy hai phiên Claude trên DP-2. Edge và VS Code đã đóng |
| Nền gnome-shell lúc notch ẩn | **0,3–0,7% CPU, 3–11 wakeup/s, GPU ~0%** |

## 2. Kết quả (lần đo 2)

| Chỉ số | Đo được | Ngưỡng | |
|---|---|---|---|
| CPU gnome-shell nhàn rỗi, extension bật so với tắt (ABBA, 60 s/khối, trung vị) | −0,175 điểm | ≤ +0,3 | ✅ |
| CPU tiến trình notch nhàn rỗi (khối cao nhất) | 0,0% | ≤ 0,5% | ✅ |
| Wakeup tiến trình notch nhàn rỗi | 0,03/s | ≤ 1/s | ✅ |
| Khung rớt khi mở/đóng (4 khối × 20 chu kỳ × mở+đóng = 160 animation, 9210 khung) | 6 | 0 | ❌ (xem §3.2) |
| Animation không có khung nào | 1 | 0 | ❌ (xem §3.3) |
| Thời gian dispatch khung của Mutter, p99 (khối cao nhất) | 1,786 ms | ≤ 6,944 ms (1 chu kỳ 144 Hz) | ✅ |
| CPU gnome-shell thêm do kính, lúc mở/đóng liên tục | +1,777 điểm | ≤ +1,0 | ❌ (xem §3.1) |
| RSS gnome-shell tăng sau 100 chu kỳ | 0,61 MiB | ≤ 15 MiB | ✅ |
| RSS tiến trình notch tăng sau 100 chu kỳ | 0 KiB | | |

Số chi tiết theo khối:

| Khối | gnome-shell CPU / GPU | notch CPU | Khung rớt (mở + đóng) |
|---|---|---|---|
| idle, bật | 0,32% / 0,0% | 0,0% | |
| idle, tắt | 0,67% / 0,08% | | |
| idle, tắt | 0,43% / 0,02% | | |
| idle, bật | 0,43% / 0,0% | 0,0% | |
| frames, có kính (khối đầu) | 11,27% / 3,95% | 4,78% | 0 + 0 |
| frames, không kính | 8,30% / 3,08% | 3,75% | 1 + 1 |
| frames, không kính | 8,72% / 3,29% | 3,75% | 2 + 1 |
| frames, có kính | 9,30% / 3,76% | 3,75% | 1 + 0 (+1 lần đóng không có khung) |

## 3. Phân tích các ngưỡng hỏng

### 3.1 Kính +1,78 điểm: hỏng, nhưng con số chưa chắc

Hai khối không kính sát nhau (8,30% và 8,72%), còn hai khối có kính lệch nhau 2 điểm (11,27% và 9,30%). Khối có kính cao hơn là khối đầu tiên dùng kính, khớp với ghi chú T6: "block đầu tiên có kính lần nào cũng cao hơn hẳn, nhiều khả năng do biên dịch shader blur". Nếu chỉ tính khối có kính thứ hai, độ chênh là +0,79 điểm, tức là đạt. Lấy trung vị như bộ đo thì +1,78, tức là hỏng. Chi phí thật nằm trong khoảng 0,8–2,8 điểm.

Cần làm: cho bộ đo chạy một khối khởi động (bỏ số) trước khối có kính đầu tiên, rồi đo lại. Nếu vẫn > 1,0 thì sửa cách kính chạy lúc animation ở 144 Hz (quyết định 9).

### 3.2 6 khung rớt: do tiến trình notch, không do kính

Cả 6 khung đều thuộc loại `late_content`: khung của tiến trình notch tới trễ so với vblank, không phải shell vẽ chậm (0 `slow_paint`, dispatch p99 chỉ 1,8 ms). 5 trong 6 khung rớt nằm ở khối không kính. Tỉ lệ rớt 0,07%. Lúc animation, tiến trình notch tốn 3,7–4,8% CPU. Tiến trình notch đã vẽ theo frame clock của GTK (`add_tick_callback` trong `notch/stage.rs`), nên cần xem phần nào của một khung đôi khi vượt quá 6,9 ms: tính hình, vẽ Cairo hay đổi input region.

### 3.3 1 animation không có khung: notch tự đóng sớm

Trong khối có kính thứ hai, chu kỳ 7 có lần mở chạy liền 814 ms (118 khung), dài gần gấp đôi bình thường (~515 ms với kính, gồm cả fade-in). Lần đóng gửi sau đó 1 s không tạo ra khung nào. Vậy là notch đã tự mở rồi đóng ngay trong chu kỳ đó, nên lệnh đóng của bộ đo không còn gì để chạy. 39 chu kỳ còn lại bình thường.

Nguyên nhân chưa rõ. Có hai nghi vấn, cả hai đều là đường đóng tự động khi con trỏ rời notch:
- `COLLAPSE_AFTER_LEAVE` (400 ms) trong `crates/nusa-island/src/app.rs`: thu gọn khi nhận sự kiện rời con trỏ lúc đang mở rộng. Lúc notch mở rộng, input region đổi theo, nên có thể sinh ra sự kiện vào/rời giả với con trỏ đang nằm gần đó. Thời lượng 814 ms (≈ 400 ms mở + 400 ms đóng) khớp với nghi vấn này.
- Timer ẩn của `revealPolicy` (`hide-delay` 1000 ms) trong extension.

Nếu là do bộ đo mở bằng lệnh trong khi con trỏ nằm ở chỗ khác, thì người dùng thật không gặp. Nếu do sự kiện rời giả, thì người dùng sẽ thấy notch tự đóng. Cần ghi log sự kiện con trỏ để phân biệt.

## 4. Việc còn lại để đóng T7

1. Thêm khối khởi động kính vào bộ đo, đo lại chi phí kính (§3.1). Nếu vẫn > 1,0 điểm thì sửa.
2. Đưa khung rớt `late_content` về 0 (§3.2).
3. Tìm vì sao notch tự đóng sớm 1/40 lần (§3.3).
4. Đo DP-2 60 Hz.

Khi đo: đóng Edge, VS Code và mọi app đang vẽ liên tục, để máy yên ~10 phút, không tắt máy.

## 5. Lần đo 1 (21:32, nền bẩn, chỉ để tham khảo)

`out/perf/20261205-213259/report.json`. Edge được mở lúc 21:32:23, 36 s trước khi đo, và chạy suốt bản đo (renderer ~49% CPU, tiến trình GPU ~32%). Mutter vẽ ~60 khung/s trên eDP-1 và ~44 khung/s trên DP-2 dù không ai chạm máy. Nền gnome-shell vì vậy lên 16–19% CPU, ~900 wakeup/s, GPU 30%.

| Chỉ số | Lần 1 (nền bẩn) | Lần 2 (nền sạch) |
|---|---|---|
| CPU shell nhàn rỗi, bật so với tắt | +0,516 (nhiễu ±2 điểm) | −0,175 |
| Khung rớt | 36 (18 `late_content`, 18 `slow_paint`) | 6 (6 `late_content`) |
| Dispatch p99 | 4,597 ms | 1,786 ms |
| Kính lúc animation | +4,54 điểm | +1,78 điểm |
| RSS shell sau 100 chu kỳ | +0,43 MiB | +0,61 MiB |

Bài học: nền bận làm tăng cả chi phí kính (blur lại trên nội dung đang đổi) lẫn số khung `slow_paint`. Số của lần 1 không dùng để kết luận.

## 6. Cách đo lại

```
make test-tools                         # test phần thuần của bộ đo
make perf                               # ~10 phút, không dùng máy trong lúc đo
tools/perf/baseline.py idle --seconds 120
tools/perf/baseline.py frames --cycles 20
```

Bộ đo bật/tắt extension và kính trong lúc chạy. Nếu bị dừng giữa chừng (Ctrl-C, đóng terminal, đăng xuất, tắt máy) thì nó vẫn trả cả hai về như cũ. Nếu gnome-shell không còn nhận lệnh, nó ghi thẳng vào gsettings. Đường SIGTERM đã kiểm trên phiên thật, còn đường ghi gsettings dự phòng mới có unit test cho phần tính danh sách. Lần đo lúc 19:24 chưa có cơ chế này: máy tắt giữa khối "tắt", nên extension bị để ở trạng thái tắt.

## 7. Nền chung (T11 — hoãn đo phiên thật sang sau Mốc 2–3)

> Trạng thái 2026-12-06: chủ dự án chốt **hoãn đo A/B phiên thật (`make perf`)** của Nền chung để gộp đo một lần sau khi hoàn thành Mốc 2 và Mốc 3.

Số đo tự động đã kiểm trong sandbox (2026-12-06, nhánh `foundation`, commit T9–T10):

| Chỉ số (headless 1920×1080@60 + Broadway) | Kết quả | Ngưỡng |
|---|---|---|
| Kính A/B mở/đóng (sạch, `NUSA_DEMO=1`) | 4,47% so với 4,16% (**+0,31 điểm**) | ≤ +1,0 điểm ✅ |
| Kính A/B mở/đóng (MacTahoe + 6 extension gồm `liquid-glass`, `hidetopbar`) | 7,99% so với 7,02% (**+0,97 điểm**) | ≤ +1,0 điểm ✅ |
| Đứng yên 8 s trên Broadway (mở `demo` có nội dung + thanh tab 8 icon) | 0 khung | 0 ✅ |
| Bật/tắt 20 vòng (sạch / 6 extension người dùng) | 0 CRITICAL / JS ERROR / JS WARNING, 0 actor/process sót | 0 ✅ |
