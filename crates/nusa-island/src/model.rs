//! Trạng thái notch và cách nó phản ứng với tin từ extension và thao tác chuột.
//!
//! Thuần dữ liệu, không GTK: mọi chuyển trạng thái trả về `(Model mới, tin cần gửi)`.
//! Phần GTK (`notch`) chỉ vẽ `target_outline()` bằng animation và áp `input_rects()`.

use crate::activity::ActivityBoard;
use crate::feature::{ActivityUpdate, FeatureId, HomeSlot};
use crate::layout::{HomeLayout, Layer};
use crate::metrics::{PanelSize, TABBAR_GAP, TABBAR_HEIGHT, TABBAR_WIDTH, View};
use crate::protocol::{
    ActivityKindWire, DockSize, GlassRect, Inbound, LogLevel, OpenReason, Outbound, PROTO_VERSION,
};
use crate::shape::{self, Outline, Rect};
use crate::tabs::{TabBar, TabStep};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Nhàn rỗi: không vẽ gì, không nhận click (quyết định 10).
    Hidden,
    Collapsed,
    Expanded(View),
}

impl Mode {
    /// Tên trong tin `state`: `hidden`, `collapsed` hoặc tên màn đang mở.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Hidden => "hidden",
            Mode::Collapsed => "collapsed",
            Mode::Expanded(v) => v.as_str(),
        }
    }

    fn state_message(self) -> Outbound {
        Outbound::State {
            expanded: matches!(self, Mode::Expanded(_)),
            view: self.name().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Model {
    mode: Mode,
    dock: Option<DockSize>,
    is_visible: bool,
    is_hovered: bool,
    last_view: View,
    tabs: TabBar,
    home_layout: HomeLayout,
    activity: ActivityBoard,
    collapsed_widths: [Option<f64>; FeatureId::COUNT],
    /// Feature đang giữ dạng thu gọn theo lần cập nhật/hết hạn activity gần nhất.
    collapsed_holder: Option<FeatureId>,
    /// Lần cuối đã báo extension loại activity đang giữ (`None` = không có). So với cái này
    /// chứ không với bảng cũ, để hẹn giờ tới trễ (entry đã quá hạn trước khi `expire`) vẫn báo
    /// tắt đúng một lần, đồng thời báo chuyển `Long <-> Short`.
    reported_activity: Option<ActivityKindWire>,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub const fn new() -> Self {
        Self {
            mode: Mode::Hidden,
            dock: None,
            is_visible: true,
            is_hovered: false,
            last_view: View::Home,
            tabs: TabBar::empty(),
            home_layout: HomeLayout::full(),
            activity: ActivityBoard::new(),
            collapsed_widths: [None; FeatureId::COUNT],
            collapsed_holder: None,
            reported_activity: None,
        }
    }

    pub const fn with_tabs(self, tabs: TabBar) -> Self {
        Self { tabs, ..self }
    }

    /// Bề rộng thu gọn riêng cho từng feature (vd. OSD Mốc 3). Giá trị không hợp lệ được kẹp.
    pub fn with_collapsed_widths(self, widths: [Option<f64>; FeatureId::COUNT]) -> Self {
        let collapsed_widths = widths.map(|w| w.and_then(crate::layout::clamp_collapsed_width));
        Self {
            collapsed_widths,
            ..self
        }
    }

    /// Đặt tập các ô trên màn `Home` hiện có feature làm chủ (hoặc đang bật `demo.fill`).
    pub fn with_available_home_slots(self, slots: &[HomeSlot]) -> Self {
        Self {
            home_layout: self.home_layout.with_available(slots),
            ..self
        }
    }

    /// Áp cấu hình thứ tự / ẩn-hiện các ô từ GSettings (`Inbound::HomeSlots`) — không phát lại
    /// `Outbound::HomeSlots` để tránh vòng lặp phản hồi với extension.
    pub fn with_configured_home_slots(self, slots: &[HomeSlot]) -> Self {
        Self {
            home_layout: self.home_layout.with_configured(slots),
            ..self
        }
    }

    /// Người dùng kéo-thả sắp xếp hoặc ẩn/khôi phục ô ngay trên màn `Home`.
    /// Phát `Outbound::HomeSlots` về extension khi danh sách cấu hình đổi.
    pub fn set_home_layout_from_user(self, next: HomeLayout) -> (Self, Vec<Outbound>) {
        let prev_cfg = self.home_layout.configured_slots();
        let next_cfg = next.configured_slots();
        let updated = Self {
            home_layout: next,
            ..self
        };
        if next_cfg == prev_cfg {
            return (updated, Vec::new());
        }
        let slots = next_cfg
            .into_iter()
            .map(|s| s.as_str().to_owned())
            .collect();
        (updated, vec![Outbound::HomeSlots { slots }])
    }

    pub fn home_layout(&self) -> HomeLayout {
        self.home_layout
    }

    /// Kích thước thực của một màn (riêng `View::Home` co giãn theo `home_layout`).
    pub fn view_size(&self, view: View) -> PanelSize {
        match view {
            View::Home => self.home_layout.panel_size(),
            _ => view.size(),
        }
    }

    pub fn dock(&self) -> Option<DockSize> {
        self.dock
    }

    pub fn tabs(&self) -> TabBar {
        self.tabs
    }

    pub fn last_view(&self) -> View {
        self.last_view
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// `false` khi extension ẩn layer (overview, fullscreen, khoá máy): dừng mọi animation.
    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    /// Con trỏ đang ở trong vùng nhận click.
    pub fn is_hovered(&self) -> bool {
        self.is_hovered
    }

    /// Con trỏ vào (`true`) hoặc rời vùng nhận click. Chỉ báo extension khi đổi.
    pub fn pointer(self, inside: bool) -> (Self, Vec<Outbound>) {
        if inside == self.is_hovered {
            return (self, Vec::new());
        }
        (
            Self {
                is_hovered: inside,
                ..self
            },
            vec![Outbound::Hover { on: inside }],
        )
    }

    pub fn handle(self, msg: &Inbound) -> (Self, Vec<Outbound>) {
        match *msg {
            Inbound::Hello { proto, .. } => {
                let activity = self.reported_activity.map(|kind| Outbound::Activity {
                    on: true,
                    kind: Some(kind),
                });
                (
                    self,
                    [Some(hello_reply(proto)), activity]
                        .into_iter()
                        .flatten()
                        .collect(),
                )
            }
            Inbound::Open {
                reason: OpenReason::Hover,
            } => {
                if self.mode == Mode::Collapsed && self.is_hovered {
                    self.with_mode(Mode::Expanded(self.expand_target_from_collapsed()))
                } else {
                    (self, Vec::new())
                }
            }
            Inbound::Open { .. } => self.with_mode(Mode::Expanded(self.last_view)),
            Inbound::Close { .. } => self.close(),
            Inbound::Toggle { .. } => match self.mode {
                Mode::Expanded(_) => self.close(),
                _ => self.with_mode(Mode::Expanded(self.last_view)),
            },
            Inbound::Dock(dock) => (Self { dock, ..self }, Vec::new()),
            Inbound::Visible { on: true } => (
                Self {
                    is_visible: true,
                    ..self
                },
                Vec::new(),
            ),
            // Quyết định 7: overview/fullscreen ẩn hẳn notch, kể cả đang mở rộng.
            Inbound::Visible { on: false } => Self {
                is_visible: false,
                ..self
            }
            .with_mode(Mode::Hidden),
            Inbound::Reveal { on: true, .. } if self.mode == Mode::Hidden => {
                self.with_mode(Mode::Collapsed)
            }
            // Đang mở rộng thì người dùng đang thao tác: không ẩn theo rào áp lực.
            Inbound::Reveal { on: false, .. } if self.mode == Mode::Collapsed => {
                self.with_mode(Mode::Hidden)
            }
            Inbound::Reveal { .. } => (self, Vec::new()),
            Inbound::HomeSlots { ref slots } => (self.with_configured_home_slots(slots), Vec::new()),
            Inbound::StepTab { dir } => self.step_tab(dir),
            // Controller chuyển tin của feature cho `feature::host`, không qua đây.
            Inbound::Feature(_) => (self, Vec::new()),
        }
    }

    /// Feature `id` báo activity (nền chung T3). Chỉ báo extension khi có/không có activity đổi;
    /// ai đang giữ dạng thu gọn thì hỏi [`Self::activity_holder`].
    pub fn activity(
        self,
        id: FeatureId,
        update: ActivityUpdate,
        now_ms: u64,
    ) -> (Self, Vec<Outbound>) {
        self.with_activity(self.activity.apply(id, update, now_ms), now_ms)
    }

    /// Hẹn giờ ở [`Self::activity_deadline`] tới.
    pub fn expire_activity(self, now_ms: u64) -> (Self, Vec<Outbound>) {
        self.with_activity(self.activity.expire(now_ms), now_ms)
    }

    pub fn activity_holder(&self, now_ms: u64) -> Option<FeatureId> {
        self.activity.holder(now_ms)
    }

    /// Lúc cần hẹn giờ gọi [`Self::expire_activity`]. `None`: không cần timer nào.
    pub fn activity_deadline(&self) -> Option<u64> {
        self.activity.deadline()
    }

    fn with_activity(self, activity: ActivityBoard, now_ms: u64) -> (Self, Vec<Outbound>) {
        let holder = activity.holder(now_ms);
        let next_kind = match activity.holder_is_short(now_ms) {
            Some(true) => Some(ActivityKindWire::Short),
            Some(false) => Some(ActivityKindWire::Long),
            None => None,
        };
        let out = if next_kind == self.reported_activity {
            Vec::new()
        } else {
            vec![Outbound::Activity {
                on: next_kind.is_some(),
                kind: next_kind,
            }]
        };
        (
            Self {
                activity,
                collapsed_holder: holder,
                reported_activity: next_kind,
                ..self
            },
            out,
        )
    }

    /// Feature xin đổi màn (`Ports::select`). Đang mở rộng thì chuyển ngay; chưa mở rộng thì
    /// chỉ nhớ, lần mở sau vào thẳng màn đó (mở rộng vẫn chỉ bằng click/phím, quyết định 10c).
    pub fn select(self, view: View) -> (Self, Vec<Outbound>) {
        match self.mode {
            Mode::Expanded(_) => self.with_mode(Mode::Expanded(view)),
            _ => (
                Self {
                    last_view: view,
                    ..self
                },
                Vec::new(),
            ),
        }
    }

    /// Chọn màn mở rộng khi mở từ dạng thu gọn: nếu banner thông báo ngắn đang giữ notch thì
    /// mở thẳng vào tab `"Thông báo"`, ngược lại quay về `last_view`.
    fn expand_target_from_collapsed(&self) -> View {
        if self.collapsed_holder == Some(FeatureId::Notifications)
            && self.reported_activity == Some(ActivityKindWire::Short)
        {
            View::Notifications
        } else {
            self.last_view
        }
    }

    /// Chuyển sang tab đang bật liền trước/liền sau khi đang mở rộng (điều hướng phím mũi tên).
    pub fn step_tab(self, dir: TabStep) -> (Self, Vec<Outbound>) {
        match self.mode {
            Mode::Expanded(active) => {
                let next = self.tabs.step(active, dir);
                self.select(next)
            }
            Mode::Collapsed | Mode::Hidden => (self, Vec::new()),
        }
    }

    /// Click lên notch. Chỉ dạng thu gọn mới mở rộng (quyết định 10c: không mở bằng hover).
    pub fn click(self) -> (Self, Vec<Outbound>) {
        match self.mode {
            Mode::Collapsed => self.with_mode(Mode::Expanded(self.expand_target_from_collapsed())),
            _ => (self, Vec::new()),
        }
    }

    /// Click tại toạ độ surface `(x, y)`: dạng thu gọn thì mở rộng; đang mở rộng thì bấm tab
    /// sáng để đổi màn (tab mờ hay ngoài thanh tab thì bỏ qua).
    pub fn click_at(self, x: f64, y: f64) -> (Self, Vec<Outbound>) {
        match self.mode {
            Mode::Collapsed => self.with_mode(Mode::Expanded(self.expand_target_from_collapsed())),
            Mode::Expanded(active) => {
                let outline = self.target_outline();
                match self.tabs.hit_test(&outline, active, x, y) {
                    Some(view) => self.select(view),
                    None => (self, Vec::new()),
                }
            }
            Mode::Hidden => (self, Vec::new()),
        }
    }

    /// Vùng tại `(x, y)` có bấm được không (dạng thu gọn hoặc một tab sáng).
    pub fn is_clickable_at(&self, x: f64, y: f64) -> bool {
        match self.mode {
            Mode::Collapsed => true,
            Mode::Expanded(active) => self
                .tabs
                .hit_test(&self.target_outline(), active, x, y)
                .is_some(),
            Mode::Hidden => false,
        }
    }

    /// Chuột rời panel mở rộng đủ lâu.
    pub fn collapse_after_leave(self) -> (Self, Vec<Outbound>) {
        self.close()
    }

    fn close(self) -> (Self, Vec<Outbound>) {
        match self.mode {
            Mode::Expanded(_) => self.with_mode(Mode::Collapsed),
            _ => (self, Vec::new()),
        }
    }

    fn with_mode(self, mode: Mode) -> (Self, Vec<Outbound>) {
        if mode == self.mode {
            return (self, Vec::new());
        }
        let last_view = match mode {
            Mode::Expanded(v) => v,
            _ => self.last_view,
        };
        let next = Self {
            mode,
            last_view,
            ..self
        };
        // Ẩn thì không còn vùng nhận click, GTK có thể không báo leave: tự coi như đã rời.
        let (next, left) = if mode == Mode::Hidden {
            next.pointer(false)
        } else {
            (next, Vec::new())
        };
        (next, [vec![mode.state_message()], left].concat())
    }

    pub fn target_outline(&self) -> Outline {
        match self.mode {
            Mode::Hidden => Outline {
                width: self.collapsed_outline().width,
                ..Outline::hidden()
            },
            Mode::Collapsed => self.collapsed_outline(),
            Mode::Expanded(view) => Outline::expanded_size(self.view_size(view)),
        }
    }

    /// Hình thu gọn của một feature cụ thể (có xét bề rộng riêng của feature đó).
    pub fn collapsed_outline_for(&self, id: FeatureId) -> Outline {
        crate::layout::collapsed_outline(self.dock, self.collapsed_widths[id.index()])
    }

    /// Hình thu gọn (notch dính mép hoặc viên nang ghép thanh), mở rộng theo feature đang giữ
    /// activity nếu nó có bề rộng riêng (vd. OSD Mốc 3).
    pub fn collapsed_outline(&self) -> Outline {
        let width = self
            .collapsed_holder
            .and_then(|id| self.collapsed_widths[id.index()]);
        crate::layout::collapsed_outline(self.dock, width)
    }

    /// Lớp nội dung cần hiện (nền chung T5): màn đang mở, hoặc dạng thu gọn của feature đang giữ
    /// activity nếu nó có nội dung (`has_collapsed`). Ẩn hoặc không ai giữ: notch trống.
    pub fn content_layer(
        &self,
        now_ms: u64,
        has_collapsed: impl Fn(FeatureId) -> bool,
    ) -> Option<Layer> {
        match self.mode {
            Mode::Hidden => None,
            Mode::Expanded(view) => Some(Layer::View(view)),
            Mode::Collapsed => self
                .activity_holder(now_ms)
                .filter(|&id| has_collapsed(id))
                .map(Layer::Collapsed),
        }
    }

    pub fn is_tabbar_shown(&self) -> bool {
        matches!(self.mode, Mode::Expanded(_))
    }

    /// Vùng nhận click theo hình **đích** (S11): đổi ngay khi bắt đầu animation, phần còn lại click xuyên.
    pub fn input_rects(&self) -> Vec<Rect> {
        let target = self.target_outline();
        if !target.is_drawable() {
            return Vec::new();
        }
        let mut rects = vec![target.bounds()];
        if self.is_tabbar_shown() {
            rects.push(self.tabs.rect(&target));
        }
        rects
    }
}

fn hello_reply(proto: u32) -> Outbound {
    if proto == PROTO_VERSION {
        Outbound::Ready {
            proto: PROTO_VERSION,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    } else {
        Outbound::Log {
            level: LogLevel::Error,
            msg: format!("unsupported protocol {proto}, expected {PROTO_VERSION}"),
        }
    }
}

/// Thanh tab nổi nằm giữa, dưới đáy panel một khe `TABBAR_GAP`.
pub fn tabbar_rect(panel: &Outline) -> Rect {
    Rect {
        x: panel.center_x - TABBAR_WIDTH / 2.0,
        y: panel.height + TABBAR_GAP,
        w: TABBAR_WIDTH,
        h: TABBAR_HEIGHT,
    }
}

/// Theo dõi dải kính đã gửi extension. S12: chỉ báo dải kính khi đã đứng yên, báo `null` ngay khi
/// bắt đầu chuyển động, và không gửi lặp.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlassReport {
    /// `None`: chưa gửi lần nào.
    last: Option<Option<GlassRect>>,
}

impl GlassReport {
    pub fn update(self, is_resting: bool, outline: &Outline) -> (Self, Option<Outbound>) {
        let desired = if is_resting {
            shape::glass_rect(outline)
        } else {
            None
        };
        if self.last == Some(desired) {
            return (self, None);
        }
        (
            Self {
                last: Some(desired),
            },
            Some(Outbound::Glass { rect: desired }),
        )
    }
}

#[cfg(test)]
mod tests;
