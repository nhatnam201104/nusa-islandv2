"""Các màn Music: thường 365 × 193 (4,5 s), chọn loa 365 × 332 (7,0 s), lyrics 574 × 195 (10,0 s / 12,4 s)."""
import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from .. import fake  # noqa: E402
from ..metrics import VIEW_SIZES  # noqa: E402
from ..ui import box, centered, icon, label, place, place_center, place_text, row  # noqa: E402
from . import Actions  # noqa: E402
from .media_parts import icon_button, timeline, track_header, transport  # noqa: E402

CONTROLS_Y = 153


def _fixed(name: str) -> Gtk.Fixed:
    size = VIEW_SIZES[name]
    f = Gtk.Fixed()
    f.set_size_request(size.width, size.height)
    return f


def _full_player(f: Gtk.Fixed, actions: Actions, is_output_open: bool) -> None:
    track_header(f, 10, 42, 54, 75, 61, 81, 270)
    timeline(f, 10, 114.5, 48, 267, 354)
    icon_button(f, "view-list-bullet-symbolic", 29, CONTROLS_Y, 16, 30, ("faint",),
                callback=lambda: actions.show("music-lyrics"))
    icon_button(f, "media-playlist-shuffle-symbolic", 87, CONTROLS_Y, 18, 30, ("dim",))
    transport(f, CONTROLS_Y, 135, 208, 281)
    target = "music" if is_output_open else "music-output"
    icon_button(f, "computer-symbolic", 333, CONTROLS_Y, 18, 34, (), "square" if is_output_open else None,
                callback=lambda: actions.show(target))


def build_plain(actions: Actions) -> Gtk.Fixed:
    f = _fixed("music")
    _full_player(f, actions, is_output_open=False)
    return f


def build_output(actions: Actions) -> Gtk.Fixed:
    f = _fixed("music-output")
    _full_player(f, actions, is_output_open=True)
    place(f, box("divider"), 10, 195, 345, 1)
    tabs = Gtk.Fixed()
    place(tabs, box("chip-dark"), 0, 0, 124, 24)
    place(tabs, row(label("Đầu ra", "t12", "w7"), classes=("chip-strong",)), 2, 2, 54, 20)
    place(tabs, row(label("Ứng dụng", "t12", "w6", "dim")), 58, 2, 64, 20)
    place(f, tabs, 11, 200)
    for (icon_name, name, is_selected), cy in zip(fake.OUTPUTS, (248.5, 290, 331)):
        tile = centered(icon(icon_name, 16, *(() if is_selected else ("dim",))),
                        "square-blue" if is_selected else "square-grey")
        place_center(f, tile, 27.5, cy, 29, 29)
        place_text(f, label(name, "t13", "w6", *(() if is_selected else ("dim",)), ellipsize=True), 54, cy, 270, 18)
        if is_selected:
            place_center(f, icon("object-select-symbolic", 13), 343, cy, 16, 16)
    return f


def build_lyrics(actions: Actions) -> Gtk.Fixed:
    f = _fixed("music-lyrics")
    track_header(f, 10, 43, 55, 76, 61, 80, 165)
    timeline(f, 12, 114.5, 49, 156, 240)
    transport(f, 152.5, 53, 127, 200)
    place(f, box("divider"), 256, 52, 1, 120)
    lines = fake.LYRICS
    current = fake.LYRICS_CURRENT
    blocks = (
        (lines[current - 2] + " " + lines[current - 1], ("t16", "w7", "faint"), 69),
        (lines[current] + " " + lines[current + 1], ("t16", "w7"), 119),
        (lines[current + 2] + " " + lines[current + 3], ("t16", "w7", "ghost"), 167),
    )
    for text, classes, cy in blocks:
        w = label(text, *classes, xalign=0.5, wrap=True, justify=Gtk.Justification.CENTER)
        place_center(f, w, 416, cy, 280, 44)
    icon_button(f, "view-fullscreen-symbolic", 550, 48.5, 11, 20, ("dim",), "chip-dark",
                callback=lambda: actions.show("music-lyrics-full"))
    return f


def build_lyrics_full(actions: Actions) -> Gtk.Fixed:
    f = _fixed("music-lyrics-full")
    styles = (("t16", "w7", "ghost"), ("t16", "w7", "faint"), ("t17", "w7"), ("t16", "w7", "faint"),
              ("t16", "w7", "ghost"))
    first = fake.LYRICS_CURRENT - 2
    for i, (classes, cy) in enumerate(zip(styles, (45, 77, 109.5, 142, 175))):
        text = fake.LYRICS[(first + i) % len(fake.LYRICS)]
        place_center(f, label(text, *classes, xalign=0.5, ellipsize=True), 287, cy, 520, 24)
    icon_button(f, "window-close-symbolic", 550, 48.5, 11, 20, ("dim",), "chip-dark",
                callback=lambda: actions.show("music-lyrics"))
    return f


def build_ai(actions: Actions) -> Gtk.Fixed:
    return _placeholder("ai", "Trợ lý", "Video tham khảo không mở tab này")


def build_files(actions: Actions) -> Gtk.Fixed:
    return _placeholder("files", "Lệnh nhanh", "Video tham khảo không mở tab này")


def _placeholder(name: str, title: str, body: str) -> Gtk.Fixed:
    size = VIEW_SIZES[name]
    f = _fixed(name)
    col = box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
    col.append(label(title, "t14", "w7", xalign=0.5))
    col.append(label(body, "t11", "w5", "dim", xalign=0.5))
    place_center(f, col, size.width / 2, 80, 360, 40)
    return f
