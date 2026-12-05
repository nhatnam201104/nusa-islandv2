//! Kích thước, vị trí và chuyển động đo từ video tham khảo (`docs/notchnook-pro-20261104.mp4`).
//!
//! Quy đổi: video 1600 px ngang = màn 1470 pt, nên 1 pt = 1,088 px video; mép trên màn hình ở y = 6 px
//! video. Quyết định 8: giữ nguyên số point, 1 pt = 1 px logic trên GNOME. Số đã làm tròn tới 0,5.

/// Surface của cửa sổ client: đủ chứa panel rộng nhất (home + tai) và panel cao nhất
/// (music-output 371) + khe + thanh tab.
pub const SURFACE_WIDTH: f64 = 1100.0;
pub const SURFACE_HEIGHT: f64 = 420.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelSize {
    pub width: f64,
    pub height: f64,
}

/// Notch thu gọn (khung 0,0 s): 232 × 34, tai 9, góc dưới 11.
pub const COLLAPSED: PanelSize = PanelSize {
    width: 232.0,
    height: 34.0,
};
pub const COLLAPSED_EAR: f64 = 9.0;
pub const COLLAPSED_RADIUS: f64 = 11.0;
/// Bề rộng mặc định cho dạng thu gọn kiểu OSD (Mốc 3) và giới hạn trên cho mọi feature.
pub const OSD_COLLAPSED_WIDTH: f64 = 312.0;
pub const MAX_COLLAPSED_WIDTH: f64 = 480.0;

/// Panel mở rộng: tai lõm 13 ở mép trên, góc dưới 24.
pub const EXPANDED_EAR: f64 = 13.0;
pub const EXPANDED_RADIUS: f64 = 24.0;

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
        #[cfg(debug_assertions)]
        View::Demo,
    ];

    /// Kích thước panel (khung 2,5 s; 4,5 s; 7,0 s; 10,0 s; 15,5 s; 17,4 s; 18,5 s của video).
    pub const fn size(self) -> PanelSize {
        let (width, height) = match self {
            View::Home => (1050.0, 146.0),
            View::Music => (365.0, 193.0),
            View::MusicOutput => (365.0, 371.0),
            View::MusicLyrics | View::MusicLyricsFull => (574.0, 195.0),
            View::Calendar => (500.0, 248.0),
            View::Tray => (449.0, 122.0),
            View::Prompter | View::PrompterVoice => (571.0, 253.0),
            View::Ai | View::Files => (500.0, 180.0),
            #[cfg(debug_assertions)]
            View::Demo => (500.0, 220.0),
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
            #[cfg(debug_assertions)]
            View::Demo => "demo",
        }
    }
}

/// Dải kính ở đáy panel: cao ~85 ở mọi màn, đen đặc phía trên, mờ dần xuống đáy.
pub const GLASS_HEIGHT: f64 = 85.0;
pub const GLASS_MIN_TOP_RATIO: f64 = 0.35;
pub const GLASS_BOTTOM_ALPHA: f64 = 0.30;
pub const GLASS_RIM_ALPHA: f64 = 0.16;

/// Thanh tab nổi: viên nang 242 × 27, cách đáy panel 10, icon cách nhau 26,5.
pub const TABBAR_WIDTH: f64 = 242.0;
pub const TABBAR_HEIGHT: f64 = 27.0;
pub const TABBAR_GAP: f64 = 10.0;
pub const TABBAR_ICON_STEP: f64 = 26.5;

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
