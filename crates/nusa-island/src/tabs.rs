//! Thanh tab nổi dưới đáy panel (nền chung Q4, T6): thuần, bất biến, không GTK.
//!
//! Thứ tự cố định 8 tab theo video + Thông báo: Chính (`home`), Nhạc (`music`), Lịch (`calendar`),
//! Khay (`tray`), Nhắc chữ (`prompter`), Trợ lý (`ai`), Clipboard (`files`), Thông báo (`notifications`).
//! Tab chưa có feature nhận màn vẫn hiện (mờ) nhưng không bấm được; tab `demo` (chỉ bản debug khi
//! bật) nối thêm sau cùng.

use serde::{Deserialize, Serialize};

use crate::metrics::{TABBAR_GAP, TABBAR_HEIGHT, TABBAR_ICON_STEP, TABBAR_WIDTH, View, pt};
use crate::shape::{Outline, Rect};

/// Hướng bước sang tab liền trước hoặc liền sau khi điều hướng bằng phím mũi tên.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TabStep {
    Prev,
    Next,
}

/// Khoảng đệm hai đầu bên trong viên nang thanh tab và chiều cao viên sáng tab đang chọn.
pub const PADDING_X: f64 = pt(5.0);
pub const PILL_HEIGHT: f64 = pt(21.0);
pub const PILL_Y: f64 = (TABBAR_HEIGHT - PILL_HEIGHT) / 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabId {
    Home,
    Music,
    Calendar,
    Tray,
    Prompter,
    Ai,
    Files,
    Notifications,
    #[cfg(debug_assertions)]
    Demo,
}

impl TabId {
    /// Đủ 8 tab cố định theo thứ tự thanh tab (nền chung Q4 + Thông báo).
    pub const FIXED: [TabId; 8] = [
        TabId::Home,
        TabId::Music,
        TabId::Calendar,
        TabId::Tray,
        TabId::Prompter,
        TabId::Ai,
        TabId::Files,
        TabId::Notifications,
    ];

    pub const fn root_view(self) -> View {
        match self {
            TabId::Home => View::Home,
            TabId::Music => View::Music,
            TabId::Calendar => View::Calendar,
            TabId::Tray => View::Tray,
            TabId::Prompter => View::Prompter,
            TabId::Ai => View::Ai,
            TabId::Files => View::Files,
            TabId::Notifications => View::Notifications,
            #[cfg(debug_assertions)]
            TabId::Demo => View::Demo,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            TabId::Home => "Chính",
            TabId::Music => "Nhạc",
            TabId::Calendar => "Lịch",
            TabId::Tray => "Khay",
            TabId::Prompter => "Nhắc chữ",
            TabId::Ai => "Trợ lý",
            TabId::Files => "Clipboard",
            TabId::Notifications => "Thông báo",
            #[cfg(debug_assertions)]
            TabId::Demo => "Demo",
        }
    }

    const fn fixed_index(self) -> Option<usize> {
        match self {
            TabId::Home => Some(0),
            TabId::Music => Some(1),
            TabId::Calendar => Some(2),
            TabId::Tray => Some(3),
            TabId::Prompter => Some(4),
            TabId::Ai => Some(5),
            TabId::Files => Some(6),
            TabId::Notifications => Some(7),
            #[cfg(debug_assertions)]
            TabId::Demo => None,
        }
    }
}

/// Màn con (`music-output`, `prompter-voice`…) thuộc tab gốc của nó.
pub const fn tab_for_view(view: View) -> TabId {
    match view {
        View::Home => TabId::Home,
        View::Music | View::MusicOutput | View::MusicLyrics | View::MusicLyricsFull => TabId::Music,
        View::Calendar => TabId::Calendar,
        View::Tray => TabId::Tray,
        View::Prompter | View::PrompterVoice => TabId::Prompter,
        View::Ai => TabId::Ai,
        View::Files => TabId::Files,
        View::Notifications => TabId::Notifications,
        #[cfg(debug_assertions)]
        View::Demo => TabId::Demo,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabSlot {
    pub id: TabId,
    pub view: View,
    pub label: &'static str,
    pub enabled: bool,
    pub selected: bool,
    /// Vị trí viên sáng / ô icon tính từ góc trên trái `(0, 0)` của thanh tab.
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabBar {
    /// Bitmask cho 8 tab cố định; `Home` (bit 0) luôn bật.
    enabled_mask: u16,
    #[cfg(debug_assertions)]
    has_demo: bool,
}

impl Default for TabBar {
    fn default() -> Self {
        Self::empty()
    }
}

impl TabBar {
    /// Thanh tab mặc định: 8 tab cố định, chỉ `Home` bấm được.
    pub const fn empty() -> Self {
        Self {
            enabled_mask: 1,
            #[cfg(debug_assertions)]
            has_demo: false,
        }
    }

    /// Dựng theo danh sách màn mà các feature đã đăng ký cấp. `Home` luôn bấm được; `Demo` chỉ
    /// hiện thêm sau cùng khi có feature đăng ký `View::Demo`.
    pub fn new(owned_views: &[View]) -> Self {
        let mut enabled_mask = 1u16;
        for (i, tab) in TabId::FIXED.into_iter().enumerate().skip(1) {
            if owned_views.contains(&tab.root_view()) {
                enabled_mask |= 1 << i;
            }
        }
        Self {
            enabled_mask,
            #[cfg(debug_assertions)]
            has_demo: owned_views.contains(&View::Demo),
        }
    }

    pub const fn has_demo(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.has_demo
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    pub const fn len(&self) -> usize {
        TabId::FIXED.len() + if self.has_demo() { 1 } else { 0 }
    }

    pub const fn is_empty(&self) -> bool {
        false
    }

    pub fn width(&self) -> f64 {
        TABBAR_WIDTH + (self.len() - TabId::FIXED.len()) as f64 * TABBAR_ICON_STEP
    }

    pub fn rect(&self, panel: &Outline) -> Rect {
        let w = self.width();
        Rect {
            x: panel.center_x - w / 2.0,
            y: panel.height + TABBAR_GAP,
            w,
            h: TABBAR_HEIGHT,
        }
    }

    pub const fn is_enabled(&self, id: TabId) -> bool {
        match id.fixed_index() {
            Some(i) => (self.enabled_mask & (1 << i)) != 0,
            None => self.has_demo(),
        }
    }

    fn contains(&self, id: TabId) -> bool {
        id.fixed_index().is_some() || self.has_demo()
    }

    fn tab_ids(&self) -> Vec<TabId> {
        #[cfg(debug_assertions)]
        if self.has_demo {
            let mut ids = TabId::FIXED.to_vec();
            ids.push(TabId::Demo);
            return ids;
        }
        TabId::FIXED.to_vec()
    }

    pub fn slots(&self, active: View) -> Vec<TabSlot> {
        let candidate = tab_for_view(active);
        let selected_tab = if self.contains(candidate) {
            candidate
        } else {
            TabId::Home
        };
        let unselected_count = (self.len() - 1) as f64;
        let pill_w = self.width() - 2.0 * PADDING_X - unselected_count * TABBAR_ICON_STEP;
        let mut x = PADDING_X;
        self.tab_ids()
            .into_iter()
            .map(|id| {
                let selected = id == selected_tab;
                let w = if selected { pill_w } else { TABBAR_ICON_STEP };
                let slot = TabSlot {
                    id,
                    view: id.root_view(),
                    label: id.label(),
                    enabled: self.is_enabled(id),
                    selected,
                    rect: Rect {
                        x,
                        y: PILL_Y,
                        w,
                        h: PILL_HEIGHT,
                    },
                };
                x += w;
                slot
            })
            .collect()
    }

    /// Điểm `(surface_x, surface_y)` nằm trên ô tab nào bấm được không. Tab mờ trả về `None`.
    pub fn hit_test(
        &self,
        panel: &Outline,
        active: View,
        surface_x: f64,
        surface_y: f64,
    ) -> Option<View> {
        let bar = self.rect(panel);
        if surface_x < bar.x
            || surface_x >= bar.x + bar.w
            || surface_y < bar.y
            || surface_y >= bar.y + bar.h
        {
            return None;
        }
        let local_x = surface_x - bar.x;
        self.slots(active)
            .into_iter()
            .find(|s| local_x >= s.rect.x && local_x < s.rect.x + s.rect.w && s.enabled)
            .map(|s| s.view)
    }

    /// Chuyển sang tab đang bật liền trước/liền sau theo thứ tự hiển thị (xoay vòng, bỏ qua tab mờ).
    pub fn step(&self, active: View, dir: TabStep) -> View {
        let enabled: Vec<TabId> = self
            .tab_ids()
            .into_iter()
            .filter(|&id| self.is_enabled(id))
            .collect();
        let len = enabled.len();
        let cur = tab_for_view(active);
        let pos = enabled.iter().position(|&id| id == cur).unwrap_or(0);
        let next = match dir {
            TabStep::Next => (pos + 1) % len,
            TabStep::Prev => (pos + len - 1) % len,
        };
        enabled[next].root_view()
    }
}

#[cfg(test)]
mod tests;
