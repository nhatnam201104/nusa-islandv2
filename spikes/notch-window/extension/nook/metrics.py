"""Kích thước và vị trí đo từ video tham khảo (docs/notchnook-pro-20261104.mp4).

Quy đổi: video 1600 px ngang = màn 1470 pt, nên 1 pt = 1,088 px video. Mép trên màn hình ở y = 6 px video.
Người dùng chọn giữ nguyên số point: 1 pt = 1 px logic trên GNOME (scale 1.0).
Mọi số dưới đây đã quy về pt và làm tròn tới 0,5.
"""
from dataclasses import dataclass

# Surface của cửa sổ client: đủ chứa panel rộng nhất (Nook + tai) và panel cao nhất (Music + bảng chọn loa 371) + khe 10 + thanh tab 27.
SURFACE_WIDTH = 1100
SURFACE_HEIGHT = 420


@dataclass(frozen=True)
class PanelSize:
    width: float
    height: float


# Notch thu gọn: 232 × 34, tai 9, góc dưới 11 (khung 0,0 s).
COLLAPSED = PanelSize(232, 34)
COLLAPSED_EAR = 9.0
COLLAPSED_RADIUS = 11.0

# Panel mở rộng: tai lõm 13 ở mép trên, góc dưới 24.
EXPANDED_EAR = 13.0
EXPANDED_RADIUS = 24.0

# Kích thước panel từng màn (khung 2,5 s; 4,5 s; 7,0 s; 10,0 s; 15,5 s; 17,4 s; 18,5 s).
VIEW_SIZES = {
    "home": PanelSize(1050, 146),
    "music": PanelSize(365, 193),
    "music-output": PanelSize(365, 371),
    "music-lyrics": PanelSize(574, 195),
    "music-lyrics-full": PanelSize(574, 195),
    "calendar": PanelSize(500, 248),
    "tray": PanelSize(449, 122),
    "prompter": PanelSize(571, 253),
    "prompter-voice": PanelSize(571, 253),
    "ai": PanelSize(500, 180),
    "files": PanelSize(500, 180),
}

# Dải kính ở đáy panel: cao ~85 pt ở mọi màn, đen đặc phía trên, mờ dần xuống đáy.
GLASS_HEIGHT = 85.0
GLASS_MIN_TOP_RATIO = 0.35
GLASS_BOTTOM_ALPHA = 0.30
GLASS_RIM_ALPHA = 0.16

# Thanh tab nổi: viên nang 242 × 27, cách đáy panel 10, icon cách nhau 26,5.
TABBAR_WIDTH = 242
TABBAR_HEIGHT = 27
TABBAR_GAP = 10
TABBAR_ICON_STEP = 26.5

# Spring: mở/đóng/đổi tab ổn định sau ~400 ms (12 khung @30 fps), vọt lố ≤ 1 px.
# Video lúc mở: 63% bề rộng sau 133 ms, 92% sau 200 ms, 100% sau 400 ms.
SPRING_RESPONSE_S = 0.38
SPRING_DAMPING = 0.92
CONTENT_FADE_OUT_S = 0.12
CONTENT_FADE_IN_S = 0.22

# Rời chuột khỏi notch bao lâu thì thu gọn.
COLLAPSE_DELAY_MS = 400
