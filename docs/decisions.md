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
| 8 | Giao diện | Bố cục, vị trí và chuyển động **theo video tham khảo** `docs/notchnook-pro-20261104.mp4`, kể cả thanh tab nổi. **Quy đổi bắt buộc (cập nhật 2026-12-06): `1 pt Mac = 1,25 px logic GNOME`** (`metrics::PT_SCALE = 1.25`) cho cả lõi lẫn **mọi feature hiện tại và các mốc về sau** (`M3b`, `M4`, `M5`, `M6+`). Màn `Home` tự co giãn theo các ô đang có chủ và cấu hình `home-slots` (hỗ trợ kéo-thả sắp xếp, kéo ra ngoài để ẩn và nút tuỳ chỉnh khôi phục). Chữ, icon, ảnh và dữ liệu tự làm. Số đo: `crates/nusa-island/src/metrics.rs`. Chuyển động: ease-out bậc 3,2 trong 400 ms, đo lại từ video (thay spring của spike, xem ghi chú T2 trong `milestone-1-plan.md`) |
| 9 | Kính ở đáy notch | **Blur + gradient**: extension đặt `Shell.BlurEffect` sau dải kính, client tô gradient đen → mờ. Thay quyết định A7a (loại kính) trong tài liệu 02. **Ràng buộc từ S12:** kính chỉ hiện khi panel đã đứng yên (fade-in ngắn sau khi chuyển động dừng), không dời dải blur theo từng khung animation. **Từ T6:** fade-in theo 3 bậc chứ không theo khung, vì mỗi lần đổi opacity là một lần blur lại |
| 10 | Notch khi nhàn rỗi (chốt 2026-12-05, cập nhật 2026-12-06) | **Ẩn hẳn** khi không có sự kiện ngắn hạn: không vẽ gì, không timer. Chống mở nhầm theo **2 bước**: (a) khi có `hidetopbar`, panel trượt xuống thì notch hiện dạng ghép giữa thanh; không có `hidetopbar` thì extension tự dựng `Layout.PressureBarrier` ở đoạn giữa rộng bằng notch (`290 px`) cho lần đẩy mép có chủ đích; (b) **không tính** khi đang giữ nút chuột (kéo cửa sổ lên mép để phóng to/xếp ô), fullscreen, overview, lock screen, hoặc `ActionMode != NORMAL` (menu/modal); (c) **hover 2 bước chống di chuột nhầm**: Bước 1 (*Ẩn → Mở notch thu gọn* `290 × 43` hoặc viên nang ghép thanh) khi giữ con trỏ trong dải giữa mép trên (`hover-reveal-delay = 250 ms`, bỏ qua khi giữ nút chuột, fullscreen, overview, lock screen, `ActionMode != NORMAL`, hoặc đang trong cooldown), hoặc đẩy mép qua `EdgeBarrier`; Bước 2 (*Đang mở notch thu gọn → Mở full*) khi giữ con trỏ liên tục trên notch thu gọn (`hover-expand-delay = 500 ms`, khoá `hover-expand = true`), không kích hoạt khi đang giữ nút chuột, đang hiện OSD ngắn, hoặc vừa thoát từ màn mở rộng về dạng thu gọn (`expandBlocked` cho tới khi rời chuột) — vẫn giữ click/phím để mở rộng ngay; (d) chuột rời đi `hide-delay` (`1 s`) thì ẩn lại, sau khi ẩn có `reveal-cooldown` (`0,5 s`) không nhận kích hoạt lại; (e) **ẩn mặc định kể cả khi có phát liên tục** (`ActivityKind::Long` như nhạc đang phát): không tự hiện và không giữ notch mở liên tục; khi người dùng mở notch bằng hover/đẩy mép/phím thì nội dung phát vẫn hiện ở dạng thu gọn và tự ẩn lại sau `hide-delay` khi rời chuột. Riêng sự kiện ngắn hạn (`ActivityKind::Short`, ví dụ OSD 1500 ms) vẫn tự nhô nhanh rồi tự ẩn sau khi hết hạn. Các ngưỡng đều là khoá GSettings |
| 11 | Kênh extension ↔ tiến trình Rust (chốt 2026-12-05) | **Pipe stdin/stdout, mỗi dòng một JSON** (giao thức ở [`protocol.md`](protocol.md)). Tiến trình bắt buộc do extension spawn nên pipe luôn có, riêng tư, sống chết theo tiến trình. D-Bus chỉ thêm sau nếu cần điều khiển/debug từ ngoài |
| 12 | Quản lý vòng đời tiến trình (chốt 2026-12-05) | **Bỏ systemd `--user`**: extension spawn qua `Meta.WaylandClient` và respawn có giới hạn số lần. Lý do: cửa sổ do systemd chạy thì extension không nhận diện được để ghim (S10). Ghi đè §6.3 của tài liệu 02 |

## Lộ trình

Giao diện không có phase riêng: mỗi màn trong video (mẫu Python ở `spikes/notch-window/extension/nook/views/`) được viết lại bằng Rust cùng mốc cấp dữ liệu cho nó.

| Mốc | Nội dung |
|---|---|
| 1 | Khung vỏ: ghim cửa sổ, dời đồng hồ, mở/đóng, ẩn khi overview/fullscreen/khoá máy, bộ đo ngân sách hiệu năng. Cơ chế ghim theo [`spikes/notch-window`](../spikes/notch-window/README.md), kể cả các bẫy đã gặp. Kế hoạch: [`milestone-1-plan.md`](milestone-1-plan.md). **Đóng tạm 2026-12-05**, việc còn treo ở §9 của kế hoạch |
| Nền chung | Khung feature hai phía (giao thức tiền tố, `Feature`/`Host`, `ActivityBoard`, lớp nội dung + cross-fade, thanh tab 7 icon, màn home 5 ô, router extension, `feature-scope.sh`, hướng dẫn [`adding-a-feature.md`](adding-a-feature.md)). Kế hoạch: [`foundation-plan.md`](foundation-plan.md). **Đóng tạm 2026-12-06** (T1–T10 và tài liệu T11 xong; đo hiệu năng phiên thật gộp sau Mốc 2–3), sẵn sàng chạy song song Mốc 2–4 |
| 2 | Media (MPRIS, ảnh bìa, điều khiển, cuộn đổi bài). Màn: dạng thu gọn có sóng nhạc, màn nhạc, ô media của màn home. Kế hoạch: [`milestone-2-plan.md`](milestone-2-plan.md). **Đóng tạm 2026-12-06** (T0–T11 xong; chờ M2-T2/T12 đo phiên thật) |
| 3 | Hệ thống & OSD (volume/brightness, pin, Bluetooth, mixer từng app). Màn: ô mixer và CPU/RAM của màn home. Kế hoạch: [`milestone-3-plan.md`](milestone-3-plan.md). **Đóng tạm 2026-12-06** (T0–T10 xong; chờ M3-T11 đo phiên thật) |
| 3b | Chọn đầu ra âm thanh (`View::MusicOutput` `456 × 464 px` thuộc `system`: danh sách sink `Gvc.MixerControl` + chế độ `"Ứng dụng"` + nút `"← Nhạc"` từ nút Loa `View::Music`). Kế hoạch: [`milestone-3b-plan.md`](milestone-3b-plan.md). **Hoàn tất Pha 2 (2026-12-06)** (`84,58%` regions / `83,24%` lines trên `system/view/output.rs`, `systemMusicOutputSelection` PASS cả clean & `NUSA_USER_GTK=1`) |
| 4 | Clipboard (watcher `St.Clipboard`/`Meta.Selection` trong extension, lưu SQLite WAL `0o700`/`0o600` trong Rust, giao diện `View::Files` `.nusa-clipboard`). Kế hoạch: [`milestone-4-plan.md`](milestone-4-plan.md). **Hoàn tất Pha 2 (2026-12-06)** |
| 5 | Lock screen (`St` trong extension trên `screenShieldGroup`, chỉ media & timer, tuyệt đối không lộ clipboard). Kế hoạch: [`milestone-5-plan.md`](milestone-5-plan.md). **Hoàn tất Pha 2 (2026-12-06)** |
| 6a | Lịch & Hẹn giờ (GNOME `org.gnome.Shell.CalendarServer` + SQLite `calendar.db` WAL `0o700`/`0o600`, `View::Calendar` `625 × 310 px`, `HomeSlot::Timer` `322 × 183 px`, `HomeSlot::Week` `280 × 183 px` lấp đủ **5/5 ô Home = `1312 × 183 px`**, và Timer đếm ngược trên Lock screen). Kế hoạch: [`milestone-6a-plan.md`](milestone-6a-plan.md). **Hoàn tất Pha 2 (2026-12-06)** (`96,63%` `state`, `97,63%` `timer`, `90,73%` `db`, `91,78%` `eds` regions; toàn bộ check `calendar*` & `lockscreenTimer*` PASS cả clean & `NUSA_USER_GTK=1`) |
| 6b | Khay tệp kéo-thả (`View::Tray` `561 × 153 px`, SQLite `tray.db` WAL `0o700`/`0o600`, `Gtk.DropTarget`/`Gtk.DragSource`, tự mở thẳng `View::Tray` sau `250 ms` khi `Meta.SelectionType.SELECTION_DND` giữ kéo tệp chạm mép trên). Kế hoạch: [`milestone-6b-plan.md`](milestone-6b-plan.md). **Hoàn tất Pha 2 (2026-12-06)** (`100%` `state`, `99,12%` `protocol`, `92,05%` `db`, `92,40%` `service` regions; toàn bộ 8 check `tray*` PASS cả clean & `NUSA_USER_GTK=1`) |
| Thông báo & phím tab | Tab thứ 8 `"Thông báo"` (`View::Notifications` `625 × 248 px`) đồng bộ 2 chiều với GNOME `Main.messageTray` (`show-banners`/DND, mở, xoá, xoá hết) + banner thu gọn `390 px`, và điều hướng tab xoay vòng bằng phím mũi tên `←` / `→` (`step_tab`) |
| 6+ | AI agents (`View::Ai`), nhắc chữ (`View::Prompter`), thời tiết…: sắp xếp khi tới (mẫu Python trong `spikes/notch-window/extension/nook/views/`) |

## Ngân sách hiệu năng (Mốc 1, hàng rào hồi quy cho mọi mốc sau)

Nền đo trên phiên thật 2026-12-05 (spike tắt, các extension của người dùng vẫn bật, terminal đang mở): gnome-shell **≈ 5–6% CPU**, không phải 0,4% như lúc đo ở tài liệu 02. Mọi phép đo phải A/B cùng lúc (bật/tắt Proj trong cùng một phiên), không so với số nền cũ. Công cụ: `spikes/notch-window/measure-live.py` (CPU từ `/proc/<pid>/stat`, GPU từ DRM fdinfo `drm-engine-render`, không cần root).

| Chỉ số | Ngưỡng |
|---|---|
| CPU gnome-shell lúc notch đóng, nhàn rỗi (mẫu 60 s) | tăng ≤ +0,3 điểm % so với nền |
| Wakeup lúc nhàn rỗi | ≤ 1 lần/giây |
| Animation mở/đóng (20 chu kỳ) | 0 khung rớt ở 144 Hz (p99 ≤ 6,9 ms) và 60 Hz (p99 ≤ 16,7 ms) |
| RSS gnome-shell tăng thêm | ≤ 15 MiB sau 100 chu kỳ, không tăng dần |
| Bật/tắt extension 20 lần | không sót actor, signal, timer |
| Tiến trình Rust nhàn rỗi | ≤ 0,5% CPU, chỉ vẽ lại khi có damage |
| Đang phát nhạc, notch thu gọn (sóng nhạc chạy) | gnome-shell tăng ≤ +1,0 điểm %, tiến trình Rust ≤ 1,0% CPU. Không có nhạc thì sóng nhạc dừng hẳn, không timer |

## Spike

| ID | Câu hỏi | Trạng thái |
|---|---|---|
| S10 | Ghim cửa sổ client lên trên top bar, ẩn khỏi overview/Alt-Tab, giữ vị trí khi restack | ✅ Headless đạt (layer riêng trên `panelBox`). Chờ checklist phiên thật, xem [`spikes/notch-window`](../spikes/notch-window/README.md) |
| S11 | Click xuyên vùng trong suốt bằng input region của GTK4 | ✅ Headless đạt: đổi input region trong 1 khung. Chờ phiên thật |
| S12 | Chi phí GPU và xung đột với `liquid-glass` / `blur-my-shell` | ✅ Phiên thật: kính **đứng yên không tốn gì đo được** (GPU shell ≈0,4% có hay không có kính). **Khi animation**, 10 chu kỳ mở/đóng trong 16 s: CPU shell 41% có kính so với 29% không kính (+12 điểm), GPU dao động 22–39%. Nguyên nhân: JS dời 4 dải blur mỗi khung và Mutter blur lại. Hệ quả: ràng buộc ở quyết định 9. Không thấy `liquid-glass`/`blur-my-shell` phủ lên notch |
| S14 | Hai rào áp lực chồng nhau ở mép trên (`hidetopbar` và Proj) có cùng nhận `hit` không, hay dùng được tín hiệu hiện panel của `hidetopbar` thay cho rào riêng | ✅ Headless: **cả hai đều nhận `hit`**, nên một lần đẩy kích hoạt cả hai. Có `hidetopbar` thì Proj không dựng rào riêng mà dùng tín hiệu thanh trượt xuống (ghi chú T5 trong `milestone-1-plan.md`) |
| S13 | Vì sao CPU gnome-shell tăng khi spike chạy (3,0–3,2% so với nền) | ✅ Phiên thật: do **sóng nhạc giả ở dạng thu gọn vẽ lại 8 lần/giây** (+1,7 điểm CPU shell, client 1,57%). Tắt sóng nhạc: shell +0,14 điểm so với không có spike, client 0,03%, tức là **vỏ notch đạt ngân sách** |
