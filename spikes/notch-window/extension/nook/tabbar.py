"""Thanh tab nổi dưới notch: viên nang tối cao 27, tab đang chọn là viên sáng có icon + chữ."""
from dataclasses import dataclass

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from .art import sparkle  # noqa: E402
from .metrics import TABBAR_HEIGHT, TABBAR_ICON_STEP  # noqa: E402
from .ui import Canvas, box, icon, label, on_click  # noqa: E402

PADDING = 5
PILL_HEIGHT = 21
ICON_SIZE = 13


@dataclass(frozen=True)
class Tab:
    view: str
    title: str
    icon_name: str | None  # None: vẽ bằng Canvas (ngôi sao trợ lý)
    badge: str | None = None


TABS = (
    Tab("home", "Chính", "view-app-grid-symbolic"),
    Tab("music", "Nhạc", "media-playback-start-symbolic"),
    Tab("calendar", "Lịch", "x-office-calendar-symbolic"),
    Tab("tray", "Khay", "folder-download-symbolic", badge="0"),
    Tab("prompter", "Nhắc chữ", "format-justify-left-symbolic"),
    Tab("ai", "Trợ lý", None),
    Tab("files", "Lệnh", "utilities-terminal-symbolic"),
)


def tab_for_view(view: str) -> str:
    """Các màn con (music-output, prompter-voice...) thuộc tab gốc của chúng."""
    return view.split("-", 1)[0]


class TabBar:
    def __init__(self, on_select) -> None:
        self._on_select = on_select
        self.widget = box("tabbar")
        self.widget.set_size_request(-1, TABBAR_HEIGHT)
        self._inner = box(spacing=0)
        self._inner.set_margin_start(PADDING)
        self._inner.set_margin_end(PADDING)
        self._inner.set_valign(Gtk.Align.CENTER)
        self.widget.append(self._inner)
        self._selected = None
        self.select("home")

    def select(self, view: str) -> None:
        tab = tab_for_view(view)
        if tab == self._selected:
            return
        self._selected = tab
        while (child := self._inner.get_first_child()) is not None:
            self._inner.remove(child)
        for t in TABS:
            self._inner.append(self._pill(t) if t.view == tab else self._slot(t))

    def _glyph(self, t: Tab, *classes: str) -> Gtk.Widget:
        if t.icon_name is None:
            return Canvas(sparkle(), ICON_SIZE, ICON_SIZE)
        return icon(t.icon_name, ICON_SIZE, *classes)

    def _slot(self, t: Tab) -> Gtk.Widget:
        slot = box()
        slot.set_size_request(round(TABBAR_ICON_STEP), PILL_HEIGHT)
        g = self._glyph(t, "dim")
        g.set_hexpand(True)
        g.set_halign(Gtk.Align.CENTER)
        g.set_valign(Gtk.Align.CENTER)
        slot.append(g)
        on_click(slot, lambda v=t.view: self._on_select(v))
        return slot

    def _pill(self, t: Tab) -> Gtk.Widget:
        pill = box("tab-pill", spacing=5)
        pill.set_size_request(-1, PILL_HEIGHT)
        content = box(spacing=5)
        content.set_margin_start(9)
        content.set_margin_end(9 if t.badge is None else 4)
        content.set_valign(Gtk.Align.CENTER)
        content.append(self._glyph(t))
        content.append(label(t.title, "t11", "w7"))
        if t.badge is not None:
            badge = box("badge")
            badge.set_size_request(15, 15)
            text = label(t.badge, "t9", "w7", "dim", xalign=0.5)
            text.set_hexpand(True)
            badge.append(text)
            badge.set_valign(Gtk.Align.CENTER)
            content.append(badge)
        pill.append(content)
        return pill
