# Nền hiệu năng Mốc 1 (T7)

> Đo 2026-12-05 21:32–21:43 trên phiên thật, bằng `make perf` (`tools/perf/baseline.py all`).
> Báo cáo đầy đủ: `out/perf/20261205-213259/report.json` (không commit, `out/` bị ignore).
> Ngưỡng: [`decisions.md`](decisions.md) mục "Ngân sách hiệu năng", và ngưỡng kính của T6 trong [`milestone-1-plan.md`](milestone-1-plan.md).

**Trạng thái: chưa đạt.** 5/8 ngưỡng đạt, 3 ngưỡng hỏng (xem §3). Vì vậy T7 chưa đánh ✅.

## 1. Máy và phiên

| | |
|---|---|
| Màn hình đo | eDP-1, 1920×1080 @ 144,003 Hz (màn hình chính). DP-2 60 Hz **chưa đo**, vì bộ đo chỉ đo màn hình chính |
| Extension khác đang bật | ding, tiling-assistant, dash-to-dock, blur-my-shell, liquid-glass, hidetopbar, magic-lamp, user-theme, Battery-Health-Charging, 2 search provider |
| Nền gnome-shell lúc notch ẩn | **16–19% CPU, ~900 wakeup/s, GPU render ~30%**. Cao gấp ~3 lần nền 5–6% ghi trong `decisions.md` sáng cùng ngày. Chưa rõ nguồn |

## 2. Kết quả

| Chỉ số | Đo được | Ngưỡng | |
|---|---|---|---|
| CPU gnome-shell nhàn rỗi, extension bật so với tắt (ABBA, 60 s/khối, trung vị) | +0,516 điểm | ≤ +0,3 | ❌ (xem §3.3) |
| CPU tiến trình notch nhàn rỗi (khối cao nhất) | 0,0% | ≤ 0,5% | ✅ |
| Wakeup tiến trình notch nhàn rỗi | 0,03/s | ≤ 1/s | ✅ |
| Khung rớt khi mở/đóng (4 khối × 20 chu kỳ × mở+đóng = 160 animation, 9235 khung) | 36 | 0 | ❌ (xem §3.2) |
| Animation không có khung nào | 0 | 0 | ✅ |
| Thời gian dispatch khung của Mutter, p99 (khối cao nhất) | 4,597 ms | ≤ 6,944 ms (1 chu kỳ 144 Hz) | ✅ |
| CPU gnome-shell thêm do kính, lúc mở/đóng liên tục | +4,54 điểm | ≤ +1,0 | ❌ (xem §3.1) |
| RSS gnome-shell tăng sau 100 chu kỳ | 0,43 MiB | ≤ 15 MiB | ✅ |
| RSS tiến trình notch tăng sau 100 chu kỳ | 0 KiB | | |

Số chi tiết theo khối:

| Khối | gnome-shell CPU / GPU | notch CPU | Khung rớt (mở + đóng) |
|---|---|---|---|
| idle, bật | 18,05% / 30,2% | 0,0% | |
| idle, tắt | 16,17% / 29,7% | | |
| idle, tắt | 16,93% / 30,0% | | |
| idle, bật | 16,08% / 30,2% | 0,0% | |
| frames, có kính | 25,85% / 47,1% | 4,25% | 6 + 3 |
| frames, không kính | 21,24% / 43,1% | 3,94% | 2 + 5 |
| frames, không kính | 21,58% / 43,3% | 4,03% | 8 + 5 |
| frames, có kính | 26,05% / 46,9% | 3,92% | 3 + 4 |

## 3. Phân tích các ngưỡng hỏng

### 3.1 Kính +4,54 điểm: hỏng thật

Hai khối có kính (25,85% và 26,05%) và hai khối không kính (21,24% và 21,58%) cho số rất sát nhau, nên độ chênh không phải do nhiễu. Ở T6, trên màn 60 Hz, chênh lệch chỉ +0,69 điểm. 144 Hz có số khung animation gấp ~2,4 lần, và mỗi khung shell phải blur lại. Cần xem lại cách kính vận hành lúc animation ở tần số quét cao (quyết định 9).

### 3.2 36 khung rớt: có thật, không do kính

Có kính rớt 16 khung, không kính rớt 20, nên kính không phải nguyên nhân. Chia theo nguyên nhân: 18 `late_content` (nội dung tới trễ so với vblank) và 18 `slow_paint` (paint bắt đầu sớm nhưng xong muộn). 11/36 khung rớt nằm ở khung đầu tiên của animation (`at_ms` = 0). Tỉ lệ rớt ~0,4%, và p99 của khoảng cách khung vẫn là 6,966 ms. Nền shell đang bận (§1) có thể góp phần. Cần đo lại khi nền thấp mới tách được.

### 3.3 CPU nhàn rỗi +0,52 điểm: chưa kết luận

Hai khối cùng trạng thái "bật" chênh nhau 1,97 điểm (18,05% và 16,08%), lớn gấp ~6 lần ngưỡng 0,3. Khối "bật" thứ hai còn thấp hơn cả hai khối "tắt". Với mức nhiễu này, phép đo không đủ độ phân giải để kết luận đạt hay hỏng. Tiến trình notch dùng 0,0% CPU và 0,03 wakeup/s, nên nếu có chi phí thật thì nó nằm phía extension trong shell. Cần đo lại khi nền thấp, hoặc tăng `--seconds`.

## 4. Việc còn lại để đóng T7

> **Hoãn (chủ dự án chốt 2026-12-05):** đo lại sau khi hoàn thành toàn bộ các mốc, không đo lại giữa chừng.
> Khi đo: đóng Edge, VS Code và mọi app đang vẽ liên tục, để máy yên ~10 phút, không tắt máy.

1. ~~Tìm nguồn của nền 16–19% CPU / 900 wakeup/s của gnome-shell.~~ Đã tìm (2026-12-05 21:50): **Microsoft Edge** được mở lúc 21:32:23, 36 s trước khi đo, và chạy suốt bản đo. Renderer của Edge tốn trung bình ~49% CPU, tiến trình GPU ~32%. Capture sysprof 5 s lúc không ai chạm máy: Mutter vẫn vẽ ~60 khung/s trên eDP-1 và ~44 khung/s trên DP-2, client commit surface ~65 lần/s, chỉ vẽ lại vài vùng nhỏ cố định. Vậy số `idle` (§3.3) là nhiễu, và một phần khung rớt (§3.2) có thể do shell phải ghép khung của Edge. **Còn phải đo lại `idle` và `frames` khi nền sạch.**
2. Giảm chi phí kính lúc animation ở 144 Hz xuống ≤ +1,0 điểm. Nên đo lại khi nền sạch trước, để có con số chính xác.
3. Đo DP-2 60 Hz.

## 5. Cách đo lại

```
make test-tools                         # test phần thuần của bộ đo
make perf                               # ~10 phút, không dùng máy trong lúc đo
tools/perf/baseline.py idle --seconds 120
tools/perf/baseline.py frames --cycles 20
```

Bộ đo bật/tắt extension và kính trong lúc chạy. Nếu bị dừng giữa chừng (Ctrl-C, đóng terminal, đăng xuất, tắt máy) thì nó vẫn trả cả hai về như cũ. Nếu gnome-shell không còn nhận lệnh, nó ghi thẳng vào gsettings. Đường SIGTERM đã kiểm trên phiên thật, còn đường ghi gsettings dự phòng mới có unit test cho phần tính danh sách. Lần đo trước đó (19:24) không có cơ chế này: máy tắt giữa khối "tắt", nên extension bị để ở trạng thái tắt.
