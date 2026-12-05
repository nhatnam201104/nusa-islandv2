"""Notch thu gọn đang phát nhạc (khung 0,0 s): ảnh bìa 21 pt bên trái, sóng nhạc bên phải.

Kích thước đổi theo chế độ: dính mép trên (232 × 34) hoặc viên nang ghép vào top bar (extension gửi `dock W H`).
"""
import random

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

from ..art import album_art, equalizer  # noqa: E402
from ..ui import Canvas, on_click  # noqa: E402
from . import Actions  # noqa: E402

ART = 21
ART_INSET = 6
BARS_W, BARS_H = 10, 10
BARS_RIGHT_INSET = 14
# Sóng nhạc chỉ cần ~8 khung/giây; nhanh hơn chỉ tốn CPU (ngân sách client nhàn rỗi ≤ 0,5%).
BARS_INTERVAL_MS = 120


class CollapsedView:
    def __init__(self, actions: Actions) -> None:
        self.widget = Gtk.Fixed()
        self._art = Canvas(album_art(0.24), ART, ART)
        self._levels = [0.5, 0.9, 0.6]
        self._bars = Canvas(equalizer(self._levels), BARS_W, BARS_H)
        self.widget.put(self._art, 0, 0)
        self.widget.put(self._bars, 0, 0)
        on_click(self.widget, lambda: actions.show("home"))
        self._timer = 0
        self.resize(232, 34)

    def resize(self, width: float, height: float) -> None:
        self.widget.set_size_request(round(width), round(height))
        inset = min(ART_INSET, (height - ART) / 2)
        self.widget.move(self._art, inset + (2 if height < 34 else 0), (height - ART) / 2)
        self.widget.move(self._bars, width - BARS_RIGHT_INSET - BARS_W, (height - BARS_H) / 2)

    def set_animating(self, is_on: bool) -> None:
        if is_on and not self._timer:
            self._timer = GLib.timeout_add(BARS_INTERVAL_MS, self._tick)
        elif not is_on and self._timer:
            GLib.source_remove(self._timer)
            self._timer = 0

    def _tick(self) -> bool:
        self._levels = [min(1.0, max(0.25, v + random.uniform(-0.35, 0.35))) for v in self._levels]
        self._bars.set_draw(equalizer(self._levels))
        return GLib.SOURCE_CONTINUE
