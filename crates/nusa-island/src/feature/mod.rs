//! Các feature của notch (nền chung). Mỗi feature một thư mục, chỉ người làm mốc của feature đó sửa
//! (`tools/feature-scope.txt`). File này và `host.rs` là lõi: hợp đồng chung giữa feature và phần
//! còn lại, hướng dẫn ở Ghi chú T2 của `docs/foundation-plan.md`.
//!
//! Luật cho mọi feature: logic thuần trong `state.rs` (`apply(self, event) -> (Self, Vec<Effect>)`),
//! không thread, không runtime async thứ hai (Q2), không timer khi không cần, không import feature khác.

pub mod calendar;
pub mod clipboard;
#[cfg(debug_assertions)]
pub mod demo;
pub mod host;
pub mod media;
pub mod notifications;
pub mod system;
pub mod tray;

use std::rc::Rc;

use serde::Serialize;

use self::{
    calendar::protocol::{CalendarIn, CalendarOut},
    clipboard::protocol::{ClipboardIn, ClipboardOut},
    media::protocol::{MediaIn, MediaOut},
    notifications::protocol::{NotificationsIn, NotificationsOut},
    system::protocol::{SystemIn, SystemOut},
    tray::protocol::{TrayIn, TrayOut},
};
use crate::metrics::View;
use crate::protocol::LogLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeatureId {
    Media,
    System,
    Clipboard,
    Calendar,
    Tray,
    Notifications,
    /// Dữ liệu giả để kiểm khung (nền chung Q5): chỉ bản debug, chỉ bật khi `NUSA_DEMO=1`.
    #[cfg(debug_assertions)]
    Demo,
    /// Chủ activity ngắn giả (nền chung T9) để kiểm luật ngắn đè dài trên `ActivityBoard`.
    #[cfg(debug_assertions)]
    DemoShort,
}

impl FeatureId {
    pub const ALL: &[FeatureId] = &[
        FeatureId::Media,
        FeatureId::System,
        FeatureId::Clipboard,
        FeatureId::Calendar,
        FeatureId::Tray,
        FeatureId::Notifications,
        #[cfg(debug_assertions)]
        FeatureId::Demo,
        #[cfg(debug_assertions)]
        FeatureId::DemoShort,
    ];
    pub const COUNT: usize = Self::ALL.len();

    /// Vị trí trong [`Self::ALL`], dùng làm chỉ số mảng (ví dụ `ActivityBoard`).
    pub fn index(self) -> usize {
        self as usize
    }

    /// Tiền tố tên tin của feature, cũng là tên dùng trong log.
    pub fn as_str(self) -> &'static str {
        match self {
            FeatureId::Media => media::PREFIX,
            FeatureId::System => system::PREFIX,
            FeatureId::Clipboard => clipboard::PREFIX,
            FeatureId::Calendar => calendar::PREFIX,
            FeatureId::Tray => tray::PREFIX,
            FeatureId::Notifications => notifications::PREFIX,
            #[cfg(debug_assertions)]
            FeatureId::Demo => demo::PREFIX,
            #[cfg(debug_assertions)]
            FeatureId::DemoShort => demo::SHORT_NAME,
        }
    }
}

/// Tin từ extension cho một feature, đã parse (`<feature>.<tên>`). Host chỉ đưa cho feature có id trùng.
#[derive(Debug, Clone, PartialEq)]
pub enum FeatureIn {
    Media(MediaIn),
    System(SystemIn),
    Clipboard(ClipboardIn),
    Calendar(CalendarIn),
    Tray(TrayIn),
    Notifications(NotificationsIn),
    #[cfg(debug_assertions)]
    Demo(demo::protocol::DemoIn),
    #[cfg(debug_assertions)]
    DemoShort(demo::protocol::DemoShortIn),
    /// Chỉ có trong test của khung, vì enum của các feature thật còn rỗng.
    #[cfg(test)]
    Test {
        to: FeatureId,
        n: u32,
    },
}

impl FeatureIn {
    pub fn id(&self) -> FeatureId {
        match self {
            FeatureIn::Media(_) => FeatureId::Media,
            FeatureIn::System(_) => FeatureId::System,
            FeatureIn::Clipboard(_) => FeatureId::Clipboard,
            FeatureIn::Calendar(_) => FeatureId::Calendar,
            FeatureIn::Tray(_) => FeatureId::Tray,
            FeatureIn::Notifications(_) => FeatureId::Notifications,
            #[cfg(debug_assertions)]
            FeatureIn::Demo(_) => FeatureId::Demo,
            #[cfg(debug_assertions)]
            FeatureIn::DemoShort(_) => FeatureId::DemoShort,
            #[cfg(test)]
            FeatureIn::Test { to, .. } => *to,
        }
    }
}

/// Tin của feature gửi ra extension. Mỗi kiểu `…Out` tự mang trường `t` (`media.state`…),
/// nên ở đây ghi thẳng nội dung của nó (`untagged`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FeatureOut {
    Media(MediaOut),
    System(SystemOut),
    Clipboard(ClipboardOut),
    Calendar(CalendarOut),
    Tray(TrayOut),
    Notifications(NotificationsOut),
    #[cfg(test)]
    Test {
        from: FeatureId,
        n: u32,
    },
}

impl FeatureOut {
    pub fn id(&self) -> FeatureId {
        match self {
            FeatureOut::Media(_) => FeatureId::Media,
            FeatureOut::System(_) => FeatureId::System,
            FeatureOut::Clipboard(_) => FeatureId::Clipboard,
            FeatureOut::Calendar(_) => FeatureId::Calendar,
            FeatureOut::Tray(_) => FeatureId::Tray,
            FeatureOut::Notifications(_) => FeatureId::Notifications,
            #[cfg(test)]
            FeatureOut::Test { from, .. } => *from,
        }
    }
}

#[cfg(test)]
impl Serialize for FeatureId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// Activity cần hiện ở dạng thu gọn (quyết định 10e, nền chung Q3). Host gắn id của feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityUpdate {
    pub on: bool,
    pub kind: ActivityKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    /// Kéo dài tới khi feature gửi `on: false` (nhạc đang phát).
    Long,
    /// Tự hết sau `ms` (OSD).
    Short { ms: u32 },
}

/// Năm ô của màn home (nền chung T7), chủ cố định theo vị trí trong video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HomeSlot {
    Media,
    Timer,
    Mixer,
    Meters,
    Week,
}

impl HomeSlot {
    pub const ALL: [HomeSlot; 5] = [
        HomeSlot::Media,
        HomeSlot::Timer,
        HomeSlot::Mixer,
        HomeSlot::Meters,
        HomeSlot::Week,
    ];
    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            HomeSlot::Media => "media",
            HomeSlot::Timer => "timer",
            HomeSlot::Mixer => "mixer",
            HomeSlot::Meters => "meters",
            HomeSlot::Week => "week",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }
}

/// Phần giao diện của feature vừa hiện hoặc ẩn (`Feature::set_active`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTarget {
    View(View),
    HomeSlot(HomeSlot),
    /// Vùng trái/phải của dạng thu gọn, khi feature đang giữ activity.
    Collapsed,
}

/// Những gì feature cấp cho giao diện. Một màn hay một ô chỉ có một chủ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contributions {
    /// Màn của feature. Tab của màn gốc sáng lên (nền chung Q4).
    pub views: Vec<View>,
    pub home_slots: Vec<HomeSlot>,
    /// Feature có nội dung cho dạng thu gọn khi giữ activity.
    pub collapsed: bool,
}

/// Đường duy nhất để feature nói chuyện với phần còn lại. Không giữ tham chiếu tới Controller.
/// Host gắn sẵn id của feature: tin, log và activity đều được ghi là của feature đó.
#[derive(Clone)]
pub struct Ports {
    /// Tin ra extension. Chỉ được gửi tin của chính mình; tin của feature khác bị bỏ và ghi log.
    pub send: Rc<dyn Fn(FeatureOut)>,
    /// Ghi log về journal của shell. Không ghi dữ liệu cá nhân (tên bài, nội dung clipboard) ở mức trên `debug`.
    pub log: Rc<dyn Fn(LogLevel, String)>,
    pub activity: Rc<dyn Fn(ActivityUpdate)>,
    /// Xin đổi sang một màn (ví dụ bấm ảnh bìa ở ô Media → màn nhạc). Chỉ có tác dụng khi panel đang mở rộng.
    pub select: Rc<dyn Fn(View)>,
}

/// Hợp đồng của một feature. Mọi hàm chạy trên main loop GLib và phải trả về nhanh; việc chậm
/// thì đưa vào `gio` (bất đồng bộ) hoặc `gio::spawn_blocking`. Feature không được panic: host bắt
/// panic, ghi log và tắt hẳn feature đó, nhưng panic trong callback gio của feature thì không ai bắt.
pub trait Feature {
    fn id(&self) -> FeatureId;

    /// Gọi một lần sau khi bắt tay với extension (`hello`). Bắt đầu theo dõi nguồn dữ liệu.
    fn start(&self, _ports: Ports) {}

    /// Tin `<feature>.*` từ extension. Host chỉ gọi với tin có `id()` trùng feature này.
    fn on_message(&self, _msg: &FeatureIn) {}

    /// Layer bị ẩn (overview, fullscreen): dừng mọi animation và timer lấy mẫu. Hiện lại thì chạy tiếp.
    fn set_visible(&self, _on: bool) {}

    /// Một màn, ô home hoặc vùng thu gọn của feature vừa hiện/ẩn. Chỉ lấy mẫu định kỳ khi đang hiện.
    fn set_active(&self, _target: ViewTarget, _on: bool) {}

    /// Màn, ô home và vùng thu gọn mà feature cấp. Host gọi một lần khi dựng.
    fn contributions(&self) -> Contributions {
        Contributions::default()
    }

    /// Widget cho một màn trong `contributions().views`, cỡ `view.size()`, gốc toạ độ ở góc trên
    /// trái thân panel. Gọi lười ở lần đầu màn được mở; widget được giữ lại cho các lần sau.
    fn build_view(&self, _view: View) -> Option<gtk::Widget> {
        None
    }

    /// Widget cho một ô trong `contributions().home_slots`, cỡ `layout::home_slot_rect(slot)`.
    /// Gọi một lần khi màn home được dựng.
    fn build_home_slot(&self, _slot: HomeSlot) -> Option<gtk::Widget> {
        None
    }

    /// Nội dung dạng thu gọn khi feature giữ activity (`contributions().collapsed`). Gọi một lần.
    fn build_collapsed(&self) -> Option<CollapsedParts> {
        None
    }

    /// Bề rộng riêng cho dạng thu gọn khi feature giữ activity (`contributions().collapsed`).
    /// `None`: dùng cỡ chuẩn (`COLLAPSED.width` khi dính mép, cỡ `dock` khi ghép thanh).
    /// `Some(w)`: mở rộng tới `w` (kẹp về `[COLLAPSED.width, MAX_COLLAPSED_WIDTH]`), dùng cho OSD.
    fn collapsed_width(&self) -> Option<f64> {
        None
    }

    /// Nội dung dạng thu gọn phủ toàn thân (thay cho hai vùng vuông trái/phải của
    /// [`Self::build_collapsed`]), dùng cho OSD có thanh mức hoặc nhãn ở giữa. Gọi một lần.
    fn build_collapsed_bar(&self) -> Option<gtk::Widget> {
        None
    }
}

/// Hai vùng của dạng thu gọn: hình vuông cạnh bằng chiều cao notch, sát mép trái và mép phải
/// (`notch::collapsed`). Widget được căn giữa trong vùng của nó.
pub struct CollapsedParts {
    pub left: gtk::Widget,
    pub right: gtk::Widget,
}

/// Mọi feature của bản dựng, theo thứ tự quyết định 2. Thêm feature thì thêm một dòng ở đây.
pub fn registry() -> Vec<Rc<dyn Feature>> {
    let features: Vec<Rc<dyn Feature>> = vec![
        Rc::new(media::Media::new()),
        Rc::new(system::System::new()),
        Rc::new(clipboard::Clipboard::new()),
        Rc::new(calendar::Calendar::new()),
        Rc::new(tray::Tray::new()),
        Rc::new(notifications::Notifications::new()),
    ];
    #[cfg(debug_assertions)]
    let features = if demo::is_enabled() {
        [
            features,
            vec![
                Rc::new(demo::Demo::default()) as Rc<dyn Feature>,
                Rc::new(demo::DemoShort::default()) as Rc<dyn Feature>,
            ],
        ]
        .concat()
    } else {
        features
    };
    features
}

/// Như [`registry`], nhưng gắn callback `on_fill` cho `demo.fill` (nền chung T7/T9, chỉ debug).
#[cfg(debug_assertions)]
pub fn registry_with_demo(on_fill: Rc<dyn Fn(HomeSlot, bool)>) -> Vec<Rc<dyn Feature>> {
    let features: Vec<Rc<dyn Feature>> = vec![
        Rc::new(media::Media::new()),
        Rc::new(system::System::new()),
        Rc::new(clipboard::Clipboard::new()),
        Rc::new(calendar::Calendar::new()),
        Rc::new(tray::Tray::new()),
        Rc::new(notifications::Notifications::new()),
    ];
    if demo::is_enabled() {
        [
            features,
            vec![
                Rc::new(demo::Demo::with_fill(on_fill)) as Rc<dyn Feature>,
                Rc::new(demo::DemoShort::default()) as Rc<dyn Feature>,
            ],
        ]
        .concat()
    } else {
        features
    }
}

#[cfg(test)]
mod tests;
