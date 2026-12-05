"""CSS của notch. Nạp ở PRIORITY_USER + 1 để thắng theme GTK người dùng (bài học 5 trong README spike).

Không dùng GtkButton: theme (vd. MacTahoe) gắn padding/bóng/min-height cho `button` mà ta không ghi đè hết được.
Mọi phần tử bấm được là Box/Label/Image + GestureClick.
"""
import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

ORANGE = "#ff9f1c"
GREEN = "#3ddc84"
AMBER = "#f2b84b"
BLUE = "#2f8cff"
RED = "#ff4f45"
YELLOW = "#ffd23f"

CSS = f"""
window.nook {{ background: none; box-shadow: none; }}
.nook, .nook label {{
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  font-feature-settings: "tnum";
  text-shadow: none;
  -gtk-icon-shadow: none;
}}
.nook image {{ color: rgba(255,255,255,0.86); -gtk-icon-shadow: none; }}

.nook .t9 {{ font-size: 9px; }}   .nook .t10 {{ font-size: 10px; }} .nook .t11 {{ font-size: 11px; }}
.nook .t12 {{ font-size: 12px; }} .nook .t13 {{ font-size: 13px; }} .nook .t14 {{ font-size: 14px; }}
.nook .t15 {{ font-size: 15px; }} .nook .t16 {{ font-size: 16px; }} .nook .t17 {{ font-size: 17px; }}
.nook .t22 {{ font-size: 22px; }} .nook .t30 {{ font-size: 30px; }}
.nook .w5 {{ font-weight: 500; }} .nook .w6 {{ font-weight: 600; }} .nook .w7 {{ font-weight: 700; }}
.nook .w8 {{ font-weight: 800; }}
.nook .tight {{ letter-spacing: -0.3px; }}
.nook .caps {{ letter-spacing: 0.2px; }}

.nook .dim, .nook image.dim {{ color: rgba(255,255,255,0.55); }}
.nook .faint, .nook image.faint {{ color: rgba(255,255,255,0.32); }}
.nook .ghost, .nook image.ghost {{ color: rgba(255,255,255,0.18); }}
.nook .orange, .nook image.orange {{ color: {ORANGE}; }}
.nook .green {{ color: {GREEN}; }}
.nook .amber {{ color: {AMBER}; }}
.nook .blue, .nook image.blue {{ color: {BLUE}; }}
.nook .red {{ color: {RED}; }}
.nook .red-soft {{ color: rgba(255,79,69,0.72); }}
.nook .black, .nook image.black {{ color: #000000; }}

.nook .chip {{ background: rgba(255,255,255,0.10); border-radius: 999px; }}
.nook .chip-strong {{ background: rgba(255,255,255,0.16); border-radius: 999px; }}
.nook .chip-orange {{ background: rgba(255,159,28,0.20); border-radius: 999px; }}
.nook .chip-red {{ background: rgba(255,79,69,0.16); border-radius: 999px; }}
.nook .chip-white {{ background: #ffffff; border-radius: 999px; }}
.nook .chip-yellow {{ background: {YELLOW}; border-radius: 999px; }}
.nook .chip-blue {{ background: rgba(47,140,255,0.22); border-radius: 999px; }}
.nook .chip-dark {{ background: rgba(255,255,255,0.07); border-radius: 999px; }}
.nook .square {{ background: rgba(255,255,255,0.10); border-radius: 9px; }}
.nook .square-blue {{ background: {BLUE}; border-radius: 7px; }}
.nook .square-grey {{ background: rgba(255,255,255,0.08); border-radius: 7px; }}
.nook .today {{ background: {RED}; border-radius: 999px; }}

.nook .card {{
  background: rgba(22,22,24,0.92);
  border-radius: 14px;
  border: 1px solid rgba(255,255,255,0.06);
}}
.nook .meter {{ background: rgba(255,255,255,0.055); border-radius: 14px; }}
.nook .event {{ background: rgba(255,255,255,0.09); border-radius: 6px; }}
.nook .event-blue {{ background: rgba(47,140,255,0.16); border-radius: 6px; }}
.nook .bar-grey {{ background: rgba(255,255,255,0.55); border-radius: 2px; }}
.nook .bar-blue {{ background: {BLUE}; border-radius: 2px; }}
.nook .divider {{ background: rgba(255,255,255,0.10); }}
.nook .dash {{ border: 1.5px dashed rgba(255,255,255,0.22); border-radius: 18px; }}

.nook .track {{ background: rgba(255,255,255,0.20); border-radius: 999px; }}
.nook .fill {{ background: rgba(255,255,255,0.78); border-radius: 999px; }}
.nook .mixer {{ background: rgba(255,255,255,0.07); border-radius: 999px; }}
.nook .mixer-fill {{ background: rgba(255,255,255,0.13); border-radius: 999px; }}

.nook .tabbar {{
  background: rgba(34,31,36,0.86);
  border-radius: 999px;
  border: 1px solid rgba(255,255,255,0.07);
}}
.nook .tab-pill {{ background: rgba(255,255,255,0.13); border-radius: 999px; }}
.nook .badge {{ background: rgba(255,255,255,0.16); border-radius: 999px; }}
"""


def install() -> None:
    provider = Gtk.CssProvider()
    provider.load_from_string(CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER + 1)
