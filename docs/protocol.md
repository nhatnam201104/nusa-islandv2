# Giao thức extension ↔ tiến trình Rust

Quyết định 11: pipe stdin/stdout, **mỗi dòng một object JSON**, có trường `"t"` (type). Dòng tối đa 64 KiB (`MAX_LINE_BYTES`). Bên nhận bỏ qua và ghi log dòng không hợp lệ (JSON hỏng, `t` lạ, thiếu trường, giá trị vô nghĩa), không crash. Trường thừa thì bỏ qua, để bản cũ đọc được tin mới.

**Tên tin** (nền chung Q1): tin của core không có tiền tố (`hello`, `open`…). Tin của feature có dạng `<feature>.<tên>`, ví dụ `media.state`. Tiền tố chọn parser của feature: `crates/nusa-island/src/protocol/mod.rs` định tuyến, mỗi feature parse tin của mình ở `crates/nusa-island/src/feature/<feature>/protocol.rs`. Tiền tố lạ, tiền tố hoặc tên rỗng (`.x`, `media.`) là lỗi.

**Phiên bản:** `PROTO_VERSION = 1`. Thêm tin hay thêm trường là thay đổi cộng thêm, không tăng phiên bản (extension và binary luôn được cài cùng nhau). Chỉ tăng khi đổi nghĩa một tin đã có.

**Quy tắc sửa file này:** mỗi mốc chỉ sửa mục của feature mình (`tools/feature-scope.txt`). Tin chưa có code thì không ghi vào đây.

## core (Mốc 1)

### Extension → Rust (stdin)

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `hello` | `proto: 1`, `monitor: {w,h,scale}` (không có tần số quét: Mutter 18 không cho JS đọc; Rust lấy từ `gdk::Monitor` nếu cần) | Gửi ngay sau spawn. Rust trả `ready` |
| `open` / `close` / `toggle` | `reason: "hover"\|"click"\|"key"` | Lệnh mở/đóng |
| `dock` | `w`, `h` hoặc `null` | Ghép vào thanh (viên nang) hoặc về dạng dính mép |
| `visible` | `on: bool` | Layer bị ẩn (overview/fullscreen): Rust về `hidden` ngay, **dừng mọi animation/timer**. Hiện lại thì vẫn ẩn, chờ `reveal` |
| `reveal` | `on: bool`, `reason: "edge"\|"panel"\|"key"\|"activity"` | Extension quyết định hiện/ẩn dạng thu gọn theo quyết định 10 (rào áp lực, chuột rời 1 s). Rust chỉ vẽ, không tự đoán hover |

### Rust → extension (stdout)

| `t` | Trường | Ý nghĩa |
|---|---|---|
| `ready` | `proto: 1`, `version` | Bắt tay xong |
| `state` | `expanded: bool`, `view` | Đổi trạng thái (cho log và phép đo) |
| `activity` | `on: bool` | Có/không có activity cần hiện dạng thu gọn (nền chung T3–T4: mới nhất thắng) |
| `hover` | `on: bool` | Con trỏ vào/rời vùng nhận click của notch. Chỉ gửi khi đổi; về `hidden` thì tự gửi `false`. Extension dùng để đếm giờ ẩn (quyết định 10d) |
| `glass` | `rect: [x,y,w,h,r]` hoặc `null` | Chỉ gửi khi panel **đã đứng yên** (S12) |
| `log` | `level`, `msg` | Log về journal của shell (stderr vẫn có) |

## media (Mốc 2)

Kế hoạch: `docs/milestone-2-plan.md` Ghi chú T1 (`media.state`, `media.control`).

### Extension → Rust (stdin — media)

<!-- media:in -->
Chưa có tin.

### Rust → extension (stdout — media)

<!-- media:out -->
Chưa có tin.

---

## system (Mốc 3)

Kế hoạch: Mốc 3 (`system.*`, OSD và mixer).

### Extension → Rust (stdin — system)

<!-- system:in -->
Chưa có tin.

### Rust → extension (stdout — system)

<!-- system:out -->
Chưa có tin.

---

## clipboard (Mốc 4)

Kế hoạch: Mốc 4 (`clipboard.*`).

### Extension → Rust (stdin — clipboard)

<!-- clipboard:in -->
Chưa có tin.

### Rust → extension (stdout — clipboard)

<!-- clipboard:out -->
Chưa có tin.

---

## lockscreen (Mốc 5)

Không có tin riêng: dùng tin `media.*` mà session chuyển tiếp (nền chung Ghi chú T8).
