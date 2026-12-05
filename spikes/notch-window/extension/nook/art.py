"""Hình vẽ tự làm: ảnh bìa giả, sóng nhạc, biểu đồ CPU/RAM, thước hẹn giờ, icon chip."""
import math

import gi

gi.require_version("Gsk", "4.0")
from gi.repository import Gsk  # noqa: E402

from .geom import point, rect, rounded  # noqa: E402
from .shape import rgba  # noqa: E402
from .ui import fill_rounded, polyline, stroke  # noqa: E402


def _stop(offset, color):
    s = Gsk.ColorStop()
    s.offset, s.color = offset, color
    return s


def album_art(radius_ratio: float = 0.12):
    """Ảnh bìa trừu tượng: nền chuyển đỏ cam → tím, mặt trời tròn và hai dải núi."""
    def draw(snapshot, w, h):
        r = min(w, h) * radius_ratio
        snapshot.push_rounded_clip(rounded(0, 0, w, h, r))
        snapshot.append_linear_gradient(
            rect(0, 0, w, h), point(0, 0), point(w * 0.4, h),
            [_stop(0, rgba(0.96, 0.42, 0.25, 1)), _stop(0.55, rgba(0.62, 0.16, 0.42, 1)),
             _stop(1, rgba(0.15, 0.10, 0.36, 1))])
        sun = Gsk.PathBuilder.new()
        sun.add_circle(point(w * 0.62, h * 0.38), w * 0.17)
        snapshot.append_fill(sun.to_path(), Gsk.FillRule.WINDING, rgba(1, 0.86, 0.55, 0.92))
        for depth, color in ((0.62, rgba(0.30, 0.10, 0.38, 0.9)), (0.74, rgba(0.10, 0.06, 0.22, 0.95))):
            b = Gsk.PathBuilder.new()
            b.move_to(0, h)
            for i in range(9):
                x = w * i / 8
                b.line_to(x, h * (depth + 0.07 * math.sin(i * 1.9 + depth * 10)))
            b.line_to(w, h)
            b.close()
            snapshot.append_fill(b.to_path(), Gsk.FillRule.WINDING, color)
        snapshot.pop()
    return draw


def equalizer(levels: list[float], color=None):
    """Ba/bốn cột sóng nhạc mảnh, cao theo `levels` (0..1), căn giữa theo chiều dọc."""
    color = color or rgba(1, 1, 1, 0.85)

    def draw(snapshot, w, h):
        n = len(levels)
        bar_w = max(1.5, w / (n * 2 - 1))
        for i, level in enumerate(levels):
            bh = max(bar_w, h * level)
            fill_rounded(snapshot, i * bar_w * 2, (h - bh) / 2, bar_w, bh, bar_w / 2, color)
    return draw


def sparkline(samples: list[float], color, area: bool = False):
    """Đường biểu đồ CPU (area=False) hoặc vùng RAM (area=True) bám đáy ô."""
    def draw(snapshot, w, h):
        step = w / (len(samples) - 1)
        pts = [(i * step, h - s * h) for i, s in enumerate(samples)]
        if area:
            b = Gsk.PathBuilder.new()
            b.move_to(0, h)
            for p in pts:
                b.line_to(*p)
            b.line_to(w, h)
            b.close()
            top = min(p[1] for p in pts)
            snapshot.push_fill(b.to_path(), Gsk.FillRule.WINDING)
            snapshot.append_linear_gradient(
                rect(0, top, w, h - top), point(0, top), point(0, h),
                [_stop(0, rgba(color.red, color.green, color.blue, 0.30)),
                 _stop(1, rgba(color.red, color.green, color.blue, 0.05))])
            snapshot.pop()
        stroke(snapshot, polyline(pts), 1.4, color)
    return draw


def ruler(minutes_from: int, minutes_to: int, selected: int, color, step_pt: float):
    """Thước chọn phút: vạch mỗi phút, vạch chọn trắng cao hơn, tam giác chỉ báo bên dưới."""
    def draw(snapshot, w, h):
        count = minutes_to - minutes_from
        x0 = (w - count * step_pt) / 2
        tick_h = h - 7
        for i in range(count + 1):
            minute = minutes_from + i
            x = x0 + i * step_pt
            distance = abs(minute - selected)
            if minute == selected:
                fill_rounded(snapshot, x - 1, 0, 2, tick_h, 1, rgba(1, 1, 1, 1))
                continue
            alpha = max(0.18, 0.75 - distance * 0.045)
            th = tick_h * (0.78 if minute % 5 else 0.9)
            fill_rounded(snapshot, x - 0.6, (tick_h - th) / 2, 1.2, th,
                         0.6, rgba(color.red, color.green, color.blue, alpha))
        cx = x0 + (selected - minutes_from) * step_pt
        tri = Gsk.PathBuilder.new()
        tri.move_to(cx, h - 6)
        tri.line_to(cx + 4, h)
        tri.line_to(cx - 4, h)
        tri.close()
        snapshot.append_fill(tri.to_path(), Gsk.FillRule.WINDING, color)
    return draw


def chip_glyph(kind: str):
    """Icon nhỏ cho ô CPU (con chip) và RAM (thanh nhớ), nét mảnh."""
    def draw(snapshot, w, h):
        c = rgba(1, 1, 1, 0.8)
        if kind == "cpu":
            s = min(w, h)
            stroke(snapshot, _rounded_path(s * 0.2, s * 0.2, s * 0.6, s * 0.6, 2), 1.2, c)
            fill_rounded(snapshot, s * 0.38, s * 0.38, s * 0.24, s * 0.24, 1, c)
            for t in (0.35, 0.5, 0.65):
                for x0, y0, x1, y1 in ((t, 0.05, t, 0.2), (t, 0.8, t, 0.95), (0.05, t, 0.2, t), (0.8, t, 0.95, t)):
                    stroke(snapshot, polyline([(s * x0, s * y0), (s * x1, s * y1)]), 1.0, c)
        else:
            stroke(snapshot, _rounded_path(1, h * 0.25, w - 2, h * 0.5, 2.5), 1.2, c)
    return draw


def _rounded_path(x, y, w, h, r):
    b = Gsk.PathBuilder.new()
    b.add_rounded_rect(rounded(x, y, w, h, r))
    return b.to_path()


def sparkle():
    """Ngôi sao 4 cánh cho tab trợ lý."""
    def draw(snapshot, w, h):
        cx, cy, r = w * 0.45, h * 0.55, min(w, h) * 0.4
        b = Gsk.PathBuilder.new()
        b.move_to(cx, cy - r)
        b.quad_to(cx, cy, cx + r, cy)
        b.quad_to(cx, cy, cx, cy + r)
        b.quad_to(cx, cy, cx - r, cy)
        b.quad_to(cx, cy, cx, cy - r)
        b.close()
        b.add_circle(point(w * 0.82, h * 0.2), min(w, h) * 0.09)
        snapshot.append_fill(b.to_path(), Gsk.FillRule.WINDING, rgba(1, 1, 1, 0.78))
    return draw
