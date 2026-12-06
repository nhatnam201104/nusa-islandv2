# Hướng dẫn thêm một feature (Mốc 2–5)

Tài liệu này mô tả từng bước để thêm hoặc hoàn thiện một feature trên nền chung (`media`, `system`, `clipboard`, `lockscreen`) mà **không sửa code lõi** và **không xung đột** khi nhiều mốc chạy song song.

Mọi đường dẫn và tên hàm dưới đây trỏ trực tiếp tới code thật trong repo.

---

## 1. Phạm vi file và nhánh làm việc

Mỗi mốc chạy trên một worktree / nhánh riêng tách từ `main`:

```sh
git worktree add ../nusa-m2-media -b m2-media main
```

Bảng file được phép sửa nằm ở [`tools/feature-scope.txt`](../tools/feature-scope.txt):

| Feature | File riêng của feature |
|---|---|
| `media` | `crates/nusa-island/src/feature/media/**`, `extension/features/media.js`, `tests/unit/media*`, `tests/headless/harness/media*`, `docs/milestone-2-plan.md` |
| `system` | `crates/nusa-island/src/feature/system/**`, `extension/features/system.js`, `tests/unit/system*`, `tests/headless/harness/system*`, `docs/milestone-3-plan.md` |
| `clipboard` | `crates/nusa-island/src/feature/clipboard/**`, `extension/features/clipboard.js`, `tests/unit/clipboard*`, `tests/headless/harness/clipboard*`, `docs/milestone-4-plan.md` |
| `lockscreen` | `extension/features/lockscreen.js`, `tests/unit/lockscreen*`, `tests/headless/harness/lockscreen*`, `docs/milestone-5-plan.md` |

- **File chung (chỉ cảnh báo khi kiểm phạm vi):** `Cargo.toml`, `Cargo.lock`, `docs/protocol.md` (chỉ sửa đúng mục của feature mình), `extension/schemas/org.gnome.shell.extensions.nusa-island.gschema.xml` (chỉ thêm khoá trong khối comment của mình), `docs/decisions.md`, `docs/perf-baseline.md`, `README.md`.
- **Mọi file khác** (`model.rs`, `app.rs`, `protocol/mod.rs`, `feature/mod.rs`, `feature/host.rs`, `notch/**`, `extension/session.js`, `extension/featureRouter.js`, `extension/features/index.js`…) là **lõi**: sửa vào sẽ bị `tools/feature-scope.sh` báo lỗi. Nếu thật sự cần đổi lõi, làm một nhánh lõi riêng, merge vào `main` trước rồi rebase nhánh feature.
- Nếu `Cargo.lock` xung đột khi merge: **không sửa tay**, lấy bản của `main` rồi chạy `cargo build` để sinh lại.

Kiểm phạm vi trước mỗi lần merge:

```sh
tools/feature-scope.sh media main
```

---

## 2. Quy ước chia file trong thư mục feature Rust

Trong `crates/nusa-island/src/feature/<feature>/`:

| File | Vai trò |
|---|---|
| `mod.rs` | Khai báo `PREFIX`, struct `<Feature>` (có `pub fn new() -> Self`), implement trait `Feature` |
| `protocol.rs` | Enum `<Feature>In`, `<Feature>Out` và hàm `parse(name, value)` + test đơn vị |
| `state.rs` | Logic thuần, bất biến: `fn apply(self, event) -> (Self, Vec<Effect>)`, không GTK/D-Bus, coverage ≥ 80% |
| `service.rs` | Dịch vụ nền dùng `gio` trên GLib main loop (D-Bus, file monitor, timeout). Tác vụ chặn (vd. SQLite) đưa vào `gio::spawn_blocking` |
| `view.rs` (hoặc `view/`) | Widget GTK4 cho màn riêng, ô home và vùng thu gọn |

---

## 3. Ví dụ trọn vẹn: thêm tin `media.ping` → `media.pong`

Giả sử bạn cần thêm tin vào `media.ping` (`{"t":"media.ping","id":1}`) và tin ra `media.pong` (`{"t":"media.pong","id":1}`).

### Bước 1: Ghi giao thức trong `docs/protocol.md`

Chỉ sửa đúng phần dưới `<!-- media:in -->` và `<!-- media:out -->` trong mục `## media (Mốc 2)` của [`docs/protocol.md`](protocol.md); giữ nguyên các dòng ngăn cách `---` giữa các mục để merge không xung đột.

### Bước 2: Định nghĩa tin ở `crates/nusa-island/src/feature/media/protocol.rs`

`crates/nusa-island/src/protocol/mod.rs` đã tự tách tiền tố `media.` và gọi `media::protocol::parse(name, value)`. Bạn chỉ thêm variant vào `MediaIn`, `MediaOut` và nhánh trong `parse`:

```rust
use serde::{Deserialize, Serialize};

use super::PREFIX;
use crate::protocol::ProtocolError;

#[derive(Debug, Clone, PartialEq)]
pub enum MediaIn {
    Ping { id: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum MediaOut {
    #[serde(rename = "media.pong")]
    Pong { id: u32 },
}

#[derive(Deserialize)]
struct WirePing {
    id: u32,
}

pub fn parse(name: &str, value: &serde_json::Value) -> Result<MediaIn, ProtocolError> {
    match name {
        "ping" => {
            let w: WirePing = serde_json::from_value(value.clone())
                .map_err(|e| ProtocolError::Invalid(e.to_string()))?;
            Ok(MediaIn::Ping { id: w.id })
        }
        _ => Err(ProtocolError::unknown_message(PREFIX, name)),
    }
}
```

Lưu ý:
- `FeatureOut` dùng `#[serde(untagged)]`, nên mỗi variant của `MediaOut` **phải** tự mang trường `"t"` có đủ tiền tố (`"media.pong"`).
- Viết test ngay trong `protocol.rs`: parse qua `crate::protocol::parse_line`, kiểm lỗi thiếu trường / sai kiểu / tên tin lạ (`ProtocolError::unknown_message("media", ...)`), kiểm JSON sinh bởi `crate::protocol::encode_feature_line`.

### Bước 3: Tách logic thuần ở `crates/nusa-island/src/feature/media/state.rs`

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MediaState {
    pub pings: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    SendPong(u32),
}

impl MediaState {
    pub fn on_ping(self, id: u32) -> (Self, Vec<Effect>) {
        (Self { pings: self.pings + 1 }, vec![Effect::SendPong(id)])
    }
}
```

### Bước 4: Nối vào `crates/nusa-island/src/feature/media/mod.rs`

`feature/mod.rs::registry()` gọi `media::Media::new()`, nên bạn thoải mái thêm trường vào `pub struct Media` (bọc bằng `Cell` / `RefCell`) mà không cần đụng `feature/mod.rs`:

```rust
pub mod protocol;
mod state;

use std::cell::{Cell, RefCell};

use self::protocol::{MediaIn, MediaOut};
use self::state::{Effect, MediaState};
use super::{Feature, FeatureId, FeatureIn, FeatureOut, Ports};

pub const PREFIX: &str = "media";

#[derive(Default)]
pub struct Media {
    state: Cell<MediaState>,
    ports: RefCell<Option<Ports>>,
}

impl Media {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Feature for Media {
    fn id(&self) -> FeatureId {
        FeatureId::Media
    }

    fn start(&self, ports: Ports) {
        self.ports.replace(Some(ports));
    }

    fn on_message(&self, msg: &FeatureIn) {
        let FeatureIn::Media(MediaIn::Ping { id }) = *msg else {
            return;
        };
        let (next, effects) = self.state.get().on_ping(id);
        self.state.set(next);
        let Some(ports) = self.ports.borrow().clone() else {
            return;
        };
        for effect in effects {
            match effect {
                Effect::SendPong(id) => (ports.send)(FeatureOut::Media(MediaOut::Pong { id })),
            }
        }
    }
}
```

Các hook giao diện và cổng sẵn có trong [`crates/nusa-island/src/feature/mod.rs`](../crates/nusa-island/src/feature/mod.rs):
- `contributions()` khai báo `views` (màn riêng → tab tương ứng trên thanh tab tự sáng lên), `home_slots` (ô trên màn home co giãn động), `collapsed: true` (có nội dung dạng thu gọn khi giữ activity).
- `build_view(view)` dựng widget cỡ `view.size()` (gọi lười một lần ở lần đầu mở màn).
- `build_home_slot(slot)` dựng widget cỡ `layout::home_slot_size(slot)` (gọi một lần khi màn home dựng; chừa dải đầu `y < pt(32.0)` = `40 px` thông thoáng để lõi gắn thanh nắm kéo-thả).
- `build_collapsed()` trả `CollapsedParts { left, right }` đặt vào hai vùng vuông đầu/cuối dạng thu gọn.
- `collapsed_width()` (tuỳ chọn, mặc định `None`) mở rộng bề rộng dạng thu gọn khi feature giữ activity (vd. `Some(metrics::OSD_COLLAPSED_WIDTH)` cho OSD Mốc 3, tự kẹp trong `[COLLAPSED.width, MAX_COLLAPSED_WIDTH]`).
- `build_collapsed_bar()` (tuỳ chọn, mặc định `None`) trả một widget phủ toàn thân dạng thu gọn thay cho hai vùng vuông của `build_collapsed()` (dùng cho thanh mức / nhãn OSD).
- `set_visible(on)` báo layer ẩn/hiện (overview/fullscreen); `set_active(target, on)` báo màn / ô home / vùng thu gọn vừa vào hoặc rời cây vẽ.
- 4 cổng trong `Ports`:
  - `(ports.send)(FeatureOut::Media(...))`: gửi tin ra extension (host chặn nếu gửi tin mang id feature khác).
  - `(ports.log)(LogLevel::Debug, ...)`: ghi log ra journal (tự gắn tiền tố `media: `).
  - `(ports.activity)(ActivityUpdate { on, kind })`: báo activity kéo dài (`ActivityKind::Long`) hoặc ngắn (`ActivityKind::Short { ms }`) vào `ActivityBoard`.
  - `(ports.select)(View::Music)`: xin chuyển màn (đang mở rộng thì đổi ngay, đang ẩn/thu gọn thì nhớ cho lần mở kế tiếp).

### Bước 5: Nhận tin ở `extension/features/media.js`

`extension/features/index.js` đã import sẵn 4 feature; `extension/featureRouter.js` tự định tuyến `media.*` vào `media.js` (và chuyển tiếp cho `lockscreen.js` nhờ `WATCHES = ['media']`):

```js
export const PREFIX = 'media';

export function create({send, log, settings}) {
    let lastPong = null;
    return {
        latest: () => lastPong,
        onMessage(msg) {
            if (msg.t === 'media.pong') {
                lastPong = msg.id;
                log.debug(`pong ${msg.id}`);
            }
        },
        onClientReady() {
            // Tiến trình Rust vừa (re)start: gửi lại cấu hình nếu cần.
        },
        destroy() {
            // Bắt buộc gỡ mọi signal, timer, actor đã tạo.
            lastPong = null;
        },
    };
}
```

- Extension khác hoặc kịch bản headless có thể đọc state công khai qua `session.feature('media')`.
- Feature đọc dữ liệu nhạy cảm (như `clipboard`) **phải** tự dừng khi `Main.sessionMode.isLocked` (chuẩn bị sẵn cho Mốc 5 đổi `session-modes`).

### Bước 6: Thêm khoá GSettings (nếu cần)

Chỉ chèn `<key name="<feature>-<tên>" ...>` vào giữa hai dòng comment `<!-- feature: <feature> ... — bắt đầu -->` và `— kết thúc -->` trong [`extension/schemas/org.gnome.shell.extensions.nusa-island.gschema.xml`](../extension/schemas/org.gnome.shell.extensions.nusa-island.gschema.xml). Không sửa các khối ngăn cách tĩnh ở giữa. Kiểm cú pháp bằng:

```sh
glib-compile-schemas --strict --dry-run extension/schemas
```

### Bước 7: Test đơn vị và kịch bản headless

- **Unit JS:** thêm file `tests/unit/<feature>*.test.mjs` (tách logic thuần khỏi `gi://` để chạy bằng `node --test tests/unit`).
- **Headless:** mở file stub `tests/headless/harness/<feature>Steps.js` và thêm các hàm `async run => { ... }` vào mảng `export const steps = [...]`. Harness trong `tests/headless/harness/extension.js` tự chạy mọi bước trong mảng này. Nếu cần file phụ trợ (vd. `mediaFakePlayer.js`), đặt cùng tiền tố `tests/headless/harness/<feature>*`.

---

## 4. Luật bắt buộc cho mọi feature

1. **Quy đổi kích thước 1,25× (Quyết định 8):** Mọi số đo toạ độ, khoảng cách, cỡ icon và kích thước widget lấy từ spike hoặc video (`pt Mac`) **phải** quy đổi qua `crate::metrics::{pt, pt_px, pt_f32, pt_i32}` (`PT_SCALE = 1.25`), cỡ chữ CSS nhân `1,25×`, và cỡ ô `Home` lấy từ `crate::layout::home_slot_size(slot)`. Ô `Home` không đặt điều khiển bấm/kéo đè lên dải nắm kéo ở mép trên (`y < pt(30.0)`).
2. **Thuần trước, GTK/D-Bus sau:** state bất biến trong `state.rs`, không sửa tại chỗ, coverage ≥ 80%.
3. **Không thêm thread hay runtime async thứ hai (Q2):** chạy trên GLib main loop bằng `gio`.
4. **Không timer khi không cần:** chỉ chạy timer/lấy mẫu khi `set_active(..., true)` và `set_visible(true)`. Không có dữ liệu chạy thì 0 timer, 0 khung vẽ lại.
5. **Không import feature khác:** cần chia sẻ dữ liệu giữa hai feature (vd. Mốc 5 cần media) thì đi qua tin giao thức.
6. **Không lộ dữ liệu cá nhân ra log:** tên bài hát, nội dung clipboard… chỉ log ở mức `debug` (không `info`/`warn`/`error`).
7. **Dọn sạch trong `destroy()`:** mọi signal, timer, actor phía extension phải gỡ hết để qua vòng bật/tắt 20 lần của headless với `0` `CRITICAL` / `JS ERROR` / `JS WARNING`.

---

## 5. Bộ kiểm trước khi merge vào `main`

```sh
tools/feature-scope.sh <feature> main
make test-rust
cargo clippy --locked --release --all-targets -- -D warnings
make test-js
make test-tools
tools/coverage.sh
tests/headless/run.sh
make test-install
```
