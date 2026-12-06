//! Kích thước, vị trí và chuyển động đo từ video tham khảo (`docs/notchnook-pro-20261104.mp4`).
//!
//! Quy đổi gốc trong video: 1600 px ngang = màn 1470 pt. Quyết định 8 (cập nhật 2026-12-06):
//! quy đổi **`1 pt Mac = 1,25 px logic GNOME`** (`PT_SCALE = 1.25`) cho cả khung lõi và mọi feature.

/// Hệ số quy đổi từ point Mac trong video tham khảo sang px logic GNOME (Quyết định 8).
pub const PT_SCALE: f64 = 1.25;

/// Quy đổi một số đo point Mac sang px logic `f64` giữ phần thập phân (dùng cho nét vẽ, bán kính).
pub const fn pt(v: f64) -> f64 {
    v * PT_SCALE
}

/// Quy đổi một số đo point Mac sang px nguyên (`f64` đã làm tròn).
pub const fn pt_px(v: f64) -> f64 {
    (v * PT_SCALE).round()
}

/// Quy đổi một số đo point Mac sang px `f32` (dùng cho GTK/GSK/Pango).
pub const fn pt_f32(v: f64) -> f32 {
    (v * PT_SCALE) as f32
}

/// Quy đổi một số đo point Mac sang px nguyên `i32` (dùng cho `set_size_request`, `pixel_size`).
pub const fn pt_i32(v: f64) -> i32 {
    (v * PT_SCALE).round() as i32
}

/// Surface của cửa sổ client: số chẵn để `(SURFACE_WIDTH - panel_w) / 2` rơi đúng pixel nguyên
/// với các panel rộng chẵn (home 5 ô = 1312, home 3 ô = 708, music = 456, collapsed = 290).
pub const SURFACE_WIDTH: f64 = 1380.0;
pub const SURFACE_HEIGHT: f64 = 528.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelSize {
    pub width: f64,
    pub height: f64,
}

/// Notch thu gọn (232 × 34 pt → 290 × 43 px @ 1,25×), tai 9 pt (11,25), góc dưới 11 pt (13,75).
pub const COLLAPSED: PanelSize = PanelSize {
    width: pt_px(232.0),
    height: pt_px(34.0),
};
pub const COLLAPSED_EAR: f64 = pt(9.0);
pub const COLLAPSED_RADIUS: f64 = pt(11.0);
/// Bề rộng mặc định cho dạng thu gọn kiểu OSD (312 pt → 390 px) và giới hạn trên (480 pt → 600 px).
pub const OSD_COLLAPSED_WIDTH: f64 = pt_px(312.0);
pub const MAX_COLLAPSED_WIDTH: f64 = pt_px(480.0);

/// Panel mở rộng: tai lõm 13 pt (16,25) ở mép trên, góc dưới 24 pt (30).
pub const EXPANDED_EAR: f64 = pt(13.0);
pub const EXPANDED_RADIUS: f64 = pt(24.0);

/// Các màn của panel mở rộng. Màn nào thuộc mốc nào: xem lộ trình trong `docs/decisions.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    Home,
    Music,
    MusicOutput,
    MusicLyrics,
    MusicLyricsFull,
    Calendar,
    Tray,
    Prompter,
    PrompterVoice,
    Ai,
    Files,
    Notifications,
    #[cfg(debug_assertions)]
    Demo,
}

impl View {
    pub const ALL: &[View] = &[
        View::Home,
        View::Music,
        View::MusicOutput,
        View::MusicLyrics,
        View::MusicLyricsFull,
        View::Calendar,
        View::Tray,
        View::Prompter,
        View::PrompterVoice,
        View::Ai,
        View::Files,
        View::Notifications,
        #[cfg(debug_assertions)]
        View::Demo,
    ];

    /// Kích thước tối đa chuẩn của từng panel theo tỷ lệ 1,25× (màn `Home` có thể hẹp hơn tuỳ
    /// danh sách ô đang bật trong [`crate::layout::HomeLayout`]).
    pub const fn size(self) -> PanelSize {
        let (width, height) = match self {
            View::Home => (1312.0, pt_px(146.0)),
            View::Music => (pt_px(365.0), pt_px(193.0)),
            View::MusicOutput => (pt_px(365.0), pt_px(371.0)),
            View::MusicLyrics | View::MusicLyricsFull => (pt_px(574.0), pt_px(195.0)),
            View::Calendar => (pt_px(500.0), pt_px(248.0)),
            View::Tray => (pt_px(449.0), pt_px(122.0)),
            View::Prompter | View::PrompterVoice => (pt_px(571.0), pt_px(253.0)),
            View::Ai | View::Files => (pt_px(500.0), pt_px(180.0)),
            View::Notifications => (pt_px(500.0), pt_px(198.0)),
            #[cfg(debug_assertions)]
            View::Demo => (pt_px(500.0), pt_px(220.0)),
        };
        PanelSize { width, height }
    }

    /// Ngược của [`Self::as_str`].
    pub fn from_name(name: &str) -> Option<View> {
        View::ALL.iter().copied().find(|v| v.as_str() == name)
    }

    /// Tên dùng trong tin `state` gửi extension.
    pub const fn as_str(self) -> &'static str {
        match self {
            View::Home => "home",
            View::Music => "music",
            View::MusicOutput => "music-output",
            View::MusicLyrics => "music-lyrics",
            View::MusicLyricsFull => "music-lyrics-full",
            View::Calendar => "calendar",
            View::Tray => "tray",
            View::Prompter => "prompter",
            View::PrompterVoice => "prompter-voice",
            View::Ai => "ai",
            View::Files => "files",
            View::Notifications => "notifications",
            #[cfg(debug_assertions)]
            View::Demo => "demo",
        }
    }
}

/// Dải kính ở đáy panel: cao ~85 pt (106,25 px) ở mọi màn, đen đặc phía trên, mờ dần xuống đáy.
pub const GLASS_HEIGHT: f64 = pt(85.0);
pub const GLASS_MIN_TOP_RATIO: f64 = 0.35;
pub const GLASS_BOTTOM_ALPHA: f64 = 0.30;
pub const GLASS_RIM_ALPHA: f64 = 0.16;

/// Thanh tab nổi: viên nang 276 × 27 pt (345 × 33,75 px cho 8 tab cố định), cách đáy
/// panel 10 pt (12,5 px), icon cách nhau 26,5 pt (33,125 px).
pub const TABBAR_WIDTH: f64 = pt(276.0);
pub const TABBAR_HEIGHT: f64 = pt(27.0);
pub const TABBAR_GAP: f64 = pt(10.0);
pub const TABBAR_ICON_STEP: f64 = pt(26.5);

/// Chuyển động hình notch (mở, đóng, đổi màn): ease-out `1 − (1 − t)^3,2` trong 400 ms.
///
/// Fit với bề rộng notch đo từng khung của video (mở màn home khung 42→55, thu về khung 105→119,
/// bỏ khung lặp): sai số rms 3,8%, ngang mức nhiễu của video. Video không vọt lố và dừng hẳn sau
/// ~370–400 ms. Spring xuất phát từ đứng yên không khớp được (≥ 6,2% với điều kiện dừng trong
/// 420 ms) vì video bắt đầu ở vận tốc lớn nhất rồi chậm dần. Đo lại: `tools/video-notch-width.py`.
pub const MOTION_DURATION_S: f64 = 0.40;
pub const MOTION_EASE_POWER: f64 = 3.2;

/// Nội dung màn cũ mờ đi, màn mới mờ vào (bắt đầu khi màn cũ đi được nửa đường).
pub const CONTENT_FADE_OUT_S: f64 = 0.12;
pub const CONTENT_FADE_IN_S: f64 = 0.22;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn view_names_are_unique_and_kebab_case() {
        let names: HashSet<_> = View::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(names.len(), View::ALL.len());
        assert!(
            names
                .iter()
                .all(|n| n.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
        );
    }

    #[test]
    fn names_round_trip() {
        for &v in View::ALL {
            assert_eq!(View::from_name(v.as_str()), Some(v));
        }
        assert_eq!(View::from_name("nope"), None);
    }

    #[test]
    fn every_view_has_positive_size() {
        for &v in View::ALL {
            let s = v.size();
            assert!(s.width > 0.0 && s.height > 0.0, "{v:?}");
        }
    }

    #[test]
    fn collapsed_fits_inside_every_expanded_view() {
        for &v in View::ALL {
            assert!(v.size().width >= COLLAPSED.width && v.size().height >= COLLAPSED.height);
        }
    }

    #[test]
    fn wide_collapsed_bounds_are_ordered_and_fit_surface() {
        const {
            assert!(COLLAPSED.width <= OSD_COLLAPSED_WIDTH);
            assert!(OSD_COLLAPSED_WIDTH <= MAX_COLLAPSED_WIDTH);
            assert!(MAX_COLLAPSED_WIDTH + 2.0 * COLLAPSED_EAR <= SURFACE_WIDTH);
        }
    }
}
