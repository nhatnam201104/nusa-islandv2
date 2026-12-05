"""Khối dựng nhỏ cho các màn: chữ, icon, viên nang, thanh tiến độ, và Canvas vẽ tự do bằng snapshot.

Mọi màn dùng Gtk.Fixed và đặt phần tử theo toạ độ pt đo từ video, nên toạ độ ở đây là tuyệt đối.
"""
from typing import Callable

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gsk", "4.0")
gi.require_version("Pango", "1.0")
from gi.repository import Gsk, Gtk, Pango  # noqa: E402

from .geom import point, rect, rounded  # noqa: E402,F401  (re-export)
from .shape import rgba  # noqa: E402


def label(text: str, *classes: str, xalign: float = 0.0, ellipsize: bool = False,
          wrap: bool = False, justify: Gtk.Justification = Gtk.Justification.LEFT) -> Gtk.Label:
    w = Gtk.Label(label=text, xalign=xalign, yalign=0.5)
    for c in classes:
        w.add_css_class(c)
    if ellipsize:
        w.set_ellipsize(Pango.EllipsizeMode.END)
    if wrap:
        w.set_wrap(True)
        w.set_wrap_mode(Pango.WrapMode.WORD_CHAR)
        w.set_justify(justify)
    return w


def icon(name: str, size: int, *classes: str) -> Gtk.Image:
    w = Gtk.Image.new_from_icon_name(name)
    w.set_pixel_size(size)
    for c in classes:
        w.add_css_class(c)
    return w


def box(*classes: str, orientation: Gtk.Orientation = Gtk.Orientation.HORIZONTAL, spacing: int = 0) -> Gtk.Box:
    w = Gtk.Box(orientation=orientation, spacing=spacing)
    for c in classes:
        w.add_css_class(c)
    return w


def place(fixed: Gtk.Fixed, widget: Gtk.Widget, x: float, y: float,
          w: float | None = None, h: float | None = None) -> Gtk.Widget:
    if w is not None or h is not None:
        widget.set_size_request(round(w) if w is not None else -1, round(h) if h is not None else -1)
    fixed.put(widget, x, y)
    return widget


def place_text(fixed: Gtk.Fixed, widget: Gtk.Label, x: float, center_y: float, w: float,
               line_h: float = 20) -> Gtk.Label:
    """Đặt chữ theo mép trái `x` và tâm dọc `center_y` (đo từ video theo tâm dòng chữ)."""
    return place(fixed, widget, x, center_y - line_h / 2, w, line_h)


def place_center(fixed: Gtk.Fixed, widget: Gtk.Widget, cx: float, cy: float, w: float, h: float) -> Gtk.Widget:
    return place(fixed, widget, cx - w / 2, cy - h / 2, w, h)


def centered(child: Gtk.Widget, *classes: str) -> Gtk.Box:
    """Hộp chứa `child` ở chính giữa, mang class nền (viên nang, ô vuông...)."""
    b = box(*classes)
    child.set_halign(Gtk.Align.CENTER)
    child.set_valign(Gtk.Align.CENTER)
    child.set_hexpand(True)
    b.append(child)
    return b


def row(*children: Gtk.Widget, spacing: int = 6, classes: tuple[str, ...] = ()) -> Gtk.Box:
    """Viên nang mang class `classes`, các con xếp ngang ở chính giữa."""
    inner = box(spacing=spacing)
    inner.set_halign(Gtk.Align.CENTER)
    inner.set_hexpand(True)
    for child in children:
        child.set_valign(Gtk.Align.CENTER)
        inner.append(child)
    outer = box(*classes)
    outer.append(inner)
    return outer


def on_click(widget: Gtk.Widget, callback: Callable[[], None]) -> Gtk.Widget:
    gesture = Gtk.GestureClick()
    gesture.connect("released", lambda *_: callback())
    widget.add_controller(gesture)
    widget.set_cursor_from_name("pointer")
    return widget


def progress(width: float, height: float, ratio: float) -> Gtk.Fixed:
    """Thanh tiến độ: rãnh mờ + phần đã chạy."""
    f = Gtk.Fixed()
    place(f, box("track"), 0, 0, width, height)
    place(f, box("fill"), 0, 0, max(height, width * ratio), height)
    f.set_size_request(round(width), round(height))
    return f


class Canvas(Gtk.Widget):
    """Widget vẽ bằng hàm `draw(snapshot, width, height)`. Dùng cho ảnh bìa, biểu đồ, thước, sóng nhạc."""

    def __init__(self, draw: Callable[[Gtk.Snapshot, float, float], None], width: float, height: float) -> None:
        super().__init__()
        self._draw = draw
        self.set_size_request(round(width), round(height))

    def set_draw(self, draw: Callable[[Gtk.Snapshot, float, float], None]) -> None:
        self._draw = draw
        self.queue_draw()

    def do_snapshot(self, snapshot: Gtk.Snapshot) -> None:
        self._draw(snapshot, self.get_width(), self.get_height())


def fill_rounded(snapshot: Gtk.Snapshot, x: float, y: float, w: float, h: float, r: float, color) -> None:
    snapshot.push_rounded_clip(rounded(x, y, w, h, r))
    snapshot.append_color(color, rect(x, y, w, h))
    snapshot.pop()


def polyline(points: list[tuple[float, float]]) -> Gsk.Path:
    b = Gsk.PathBuilder.new()
    b.move_to(*points[0])
    for p in points[1:]:
        b.line_to(*p)
    return b.to_path()


def stroke(snapshot: Gtk.Snapshot, path: Gsk.Path, width: float, color) -> None:
    s = Gsk.Stroke.new(width)
    s.set_line_join(Gsk.LineJoin.ROUND)
    s.set_line_cap(Gsk.LineCap.ROUND)
    snapshot.append_stroke(path, s, color)


WHITE = rgba(1, 1, 1, 1)
