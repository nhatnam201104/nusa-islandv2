"""Phần media dùng chung cho các màn Music (thường, chọn loa, lyrics)."""
import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from .. import fake  # noqa: E402
from ..art import album_art  # noqa: E402
from ..ui import Canvas, box, centered, icon, label, on_click, place, place_center, place_text, progress  # noqa: E402


def track_header(f: Gtk.Fixed, art_x: float, art_y: float, art: float, text_x: float,
                 title_y: float, artist_y: float, text_w: float) -> None:
    """Ảnh bìa + tên bài + huy hiệu chất lượng + nghệ sĩ."""
    place(f, Canvas(album_art(0.13), art, art), art_x, art_y)
    title = label(fake.TRACK_TITLE, "t15", "w7", ellipsize=True)
    badge = centered(label("HQ", "t9", "w8", "black"), "chip-white")
    badge.set_size_request(17, 13)
    badge.set_valign(Gtk.Align.CENTER)
    badge.set_halign(Gtk.Align.START)
    head = box(spacing=6)
    head.set_halign(Gtk.Align.START)
    head.append(title)
    head.append(badge)
    place_text(f, head, text_x, title_y, text_w)
    place_text(f, label(fake.TRACK_ARTIST, "t14", "w5", "dim", ellipsize=True), text_x, artist_y, text_w)


def timeline(f: Gtk.Fixed, x: float, center_y: float, bar_x: float, bar_w: float, right: float) -> None:
    """'1:10  ━━━━━──────  -2:36' với số căn hai đầu."""
    place_text(f, label(fake.TRACK_ELAPSED, "t11", "w5", "dim"), x, center_y, bar_x - x - 4, 14)
    place(f, progress(bar_w, 6, fake.TRACK_RATIO), bar_x, center_y - 3)
    remaining_x = bar_x + bar_w + 6
    place_text(f, label(fake.TRACK_REMAINING, "t11", "w5", "dim", xalign=1.0),
               remaining_x, center_y, right - remaining_x, 14)


def transport(f: Gtk.Fixed, center_y: float, prev_x: float, pause_x: float, next_x: float, size: int = 26) -> None:
    """Lùi / dừng / tiến, căn theo tâm từng nút."""
    for x, name, px in ((prev_x, "media-seek-backward-symbolic", size),
                        (pause_x, "media-playback-pause-symbolic", size),
                        (next_x, "media-seek-forward-symbolic", size)):
        place_center(f, centered(icon(name, px)), x, center_y, px + 10, px + 6)


def icon_button(f: Gtk.Fixed, name: str, cx: float, cy: float, size: int, d: float,
                classes: tuple[str, ...] = (), bg: str | None = None, callback=None) -> Gtk.Widget:
    w = centered(icon(name, size, *classes), *((bg,) if bg else ()))
    place_center(f, w, cx, cy, d, d)
    if callback:
        on_click(w, callback)
    return w
