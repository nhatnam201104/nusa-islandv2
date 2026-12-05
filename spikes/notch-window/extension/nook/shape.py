"""Hình dạng notch: thân bo góc dưới + hai tai lõm nối vào mép trên màn hình, và dải kính ở đáy.

Vẽ bằng Gsk.Path (không cần cairo: máy chưa có python3-gi-cairo).
"""
from dataclasses import dataclass

import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gsk", "4.0")
from gi.repository import Gdk, Gsk  # noqa: E402

from .geom import point, rect  # noqa: E402
from .metrics import GLASS_BOTTOM_ALPHA, GLASS_HEIGHT, GLASS_MIN_TOP_RATIO, GLASS_RIM_ALPHA  # noqa: E402

# Trọng số conic cho cung 1/4 đường tròn.
_QUARTER = 0.70710678


@dataclass(frozen=True)
class Outline:
    """Thân panel nằm giữa theo trục ngang tại `center_x`, đỉnh ở y = 0."""

    center_x: float
    width: float
    height: float
    ear: float
    radius: float
    glass: float  # 0: đen đặc, 1: dải kính đầy đủ

    @property
    def left(self) -> float:
        return self.center_x - self.width / 2

    @property
    def right(self) -> float:
        return self.center_x + self.width / 2

    @property
    def glass_top(self) -> float:
        """Toạ độ y nơi bắt đầu chuyển từ đen sang kính."""
        return max(self.height * GLASS_MIN_TOP_RATIO, self.height - GLASS_HEIGHT)

    def clamped(self) -> "Outline":
        radius = max(0.0, min(self.radius, self.width / 2, self.height - self.ear))
        ear = max(0.0, min(self.ear, self.height / 2))
        return Outline(self.center_x, max(self.width, 1.0), max(self.height, 1.0), ear, radius, self.glass)


def build_path(o: Outline) -> Gsk.Path:
    o = o.clamped()
    left, right, h, e, r = o.left, o.right, o.height, o.ear, o.radius
    b = Gsk.PathBuilder.new()
    b.move_to(left - e, 0)
    b.line_to(right + e, 0)
    b.conic_to(right, 0, right, e, _QUARTER)  # tai phải (lõm)
    b.line_to(right, h - r)
    b.conic_to(right, h, right - r, h, _QUARTER)
    b.line_to(left + r, h)
    b.conic_to(left, h, left, h - r, _QUARTER)
    b.line_to(left, e)
    b.conic_to(left, 0, left - e, 0, _QUARTER)  # tai trái (lõm)
    b.close()
    return b.to_path()


def build_bottom_rim(o: Outline) -> Gsk.Path:
    """Viền sáng mảnh chạy dọc hai cạnh và đáy trong vùng kính."""
    o = o.clamped()
    left, right, h, r = o.left, o.right, o.height, o.radius
    top = max(o.glass_top + (h - o.glass_top) * 0.45, h - r)
    b = Gsk.PathBuilder.new()
    b.move_to(left + 0.5, top)
    b.line_to(left + 0.5, h - r)
    b.conic_to(left + 0.5, h - 0.5, left + r, h - 0.5, _QUARTER)
    b.line_to(right - r, h - 0.5)
    b.conic_to(right - 0.5, h - 0.5, right - 0.5, h - r, _QUARTER)
    b.line_to(right - 0.5, top)
    return b.to_path()


def rgba(r: float, g: float, b: float, a: float) -> Gdk.RGBA:
    c = Gdk.RGBA()
    c.red, c.green, c.blue, c.alpha = r, g, b, a
    return c


def _stop(offset: float, color: Gdk.RGBA) -> Gsk.ColorStop:
    s = Gsk.ColorStop()
    s.offset, s.color = offset, color
    return s


def paint(snapshot, o: Outline) -> None:
    """Tô panel: đen đặc tới glass_top rồi mờ dần xuống đáy (phần mờ để lộ lớp blur của extension)."""
    path = build_path(o)
    bounds = rect(o.left - o.ear, 0, o.width + 2 * o.ear, o.height)
    snapshot.push_fill(path, Gsk.FillRule.WINDING)
    if o.glass <= 0.001:
        snapshot.append_color(rgba(0, 0, 0, 1), bounds)
    else:
        start = o.glass_top / o.height
        bottom_alpha = 1 - (1 - GLASS_BOTTOM_ALPHA) * o.glass
        stops = [
            _stop(0.0, rgba(0, 0, 0, 1)),
            _stop(start, rgba(0, 0, 0, 1)),
            _stop(min(1.0, start + (1 - start) * 0.55), rgba(0.02, 0.02, 0.03, (1 + bottom_alpha) / 2)),
            _stop(1.0, rgba(0.04, 0.04, 0.06, bottom_alpha)),
        ]
        snapshot.append_linear_gradient(
            bounds, point(0, 0), point(0, o.height), stops)
    snapshot.pop()
    if o.glass > 0.001:
        snapshot.append_stroke(build_bottom_rim(o), Gsk.Stroke.new(1.0),
                               rgba(1, 1, 1, GLASS_RIM_ALPHA * o.glass))
