"""Màn tổng hợp 1050 × 146 (khung 2,5 s): media | hẹn giờ | mixer | CPU/RAM | dải lịch."""
import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from .. import fake  # noqa: E402
from ..art import album_art, chip_glyph, ruler, sparkline  # noqa: E402
from ..metrics import VIEW_SIZES  # noqa: E402
from ..shape import rgba  # noqa: E402
from ..ui import Canvas, box, icon, label, on_click, place, place_center, place_text, progress, row  # noqa: E402
from . import Actions  # noqa: E402
from .media_parts import icon_button, transport  # noqa: E402

DIVIDERS_X = (224, 483, 654, 825)
DIVIDER_TOP, DIVIDER_BOTTOM = 35, 138


def build(actions: Actions) -> Gtk.Fixed:
    size = VIEW_SIZES["home"]
    f = Gtk.Fixed()
    f.set_size_request(size.width, size.height)
    for x in DIVIDERS_X:
        place(f, box("divider"), x, DIVIDER_TOP, 1, DIVIDER_BOTTOM - DIVIDER_TOP)
    _media(f, actions)
    _timer(f)
    _mixer(f)
    _meters(f)
    _week(f)
    return f


def _media(f: Gtk.Fixed, actions: Actions) -> None:
    art = Canvas(album_art(0.12), 85, 85)
    place(f, art, 12, 38)
    place_text(f, label(fake.TRACK_TITLE, "t13", "w7", xalign=0.5, ellipsize=True), 107, 55, 112, 17)
    place_text(f, label(fake.TRACK_ARTIST, "t12", "w5", "dim", xalign=0.5, ellipsize=True), 107, 69, 112, 15)
    transport(f, 90, 122, 162, 200, size=18)
    place_text(f, label(fake.TRACK_ELAPSED, "t9", "w5", "dim"), 111, 115, 26, 12)
    place(f, progress(39, 4, 0.3), 141, 113)
    place_text(f, label("-2:38", "t9", "w5", "dim", xalign=1.0), 183, 115, 32, 12)
    on_click(art, lambda: actions.show("music"))


def _timer(f: Gtk.Fixed) -> None:
    focus = row(label("Tập trung", "t12", "w6", "orange"), classes=("chip-orange",))
    place(f, focus, 248, 33, 62, 22)
    place(f, row(label("Nghỉ", "t12", "w6", "dim"), classes=("chip",)), 315, 33, 58, 22)
    place_text(f, label("25:00", "t30", "w7", "orange", "tight"), 379, 39, 90, 34)
    for minute, x in ((15, 260), (20, 307), (25, 354), (30, 401), (35, 448)):
        classes = ("t10", "w7") if minute == 25 else ("t10", "w6", "orange" if minute in (20, 30) else "faint")
        place_center(f, label(str(minute), *classes, xalign=0.5), x, 67.5, 24, 13)
    orange = rgba(1, 0.62, 0.11, 1)
    place(f, Canvas(ruler(14, 37, 25, orange, 9.4), 222, 21), 243, 74)
    place(f, row(label("Bắt đầu", "t14", "w6", "orange"), classes=("chip-orange",)), 250, 105, 94, 29)
    icon_button(f, "audio-volume-high-symbolic", 367, 119.5, 14, 30, ("orange",), "chip-orange")
    icon_button(f, "alarm-symbolic", 407, 119.5, 14, 30, ("dim",), "chip")


def _mixer(f: Gtk.Fixed) -> None:
    x, w, h = 494, 151, 25
    for (icon_name, name, level), cy in zip(fake.MIXER, (42, 73, 104)):
        place(f, box("mixer"), x, cy - h / 2, w, h)
        place(f, box("mixer-fill"), x, cy - h / 2, max(h, w * level), h)
        place_center(f, icon(icon_name, 11), x + 13, cy, 14, 14)
        place_text(f, label(name, "t12", "w6", ellipsize=True), x + 25, cy, 82, 16)
        place_text(f, label(f"{round(level * 100)}%", "t11", "w6", "dim", xalign=1.0), x + 104, cy, 40, 16)


def _meters(f: Gtk.Fixed) -> None:
    cards = (
        (665, "cpu", f"{fake.CPU_PERCENT}%", "green", sparkline(fake.CPU_SAMPLES, rgba(0.24, 0.86, 0.52, 1))),
        (744, "ram", f"{fake.RAM_PERCENT}%", "amber",
         sparkline(fake.RAM_SAMPLES, rgba(0.95, 0.72, 0.29, 1), area=True)),
    )
    for x, kind, text, color, chart in cards:
        place(f, box("meter"), x, 27.5, 71, 106)
        place(f, Canvas(chip_glyph(kind), 13, 13), x + 9, 37.5)
        place_text(f, label(text, "t15", "w7", color, xalign=1.0), x + 22, 44, 41, 18)
        place(f, box("divider"), x + 8, 58, 55, 1)
        chart_x = x + (30 if kind == "cpu" else 34)
        place(f, Canvas(chart, x + 64 - chart_x, 34 if kind == "cpu" else 52), chart_x,
              86 if kind == "cpu" else 72)


def _week(f: Gtk.Fixed) -> None:
    today = fake.today()
    place_text(f, label(f"T{today.month}", "t22", "w8", "tight"), 835, 44, 56, 28)
    days = fake.week_strip(today)[:6]
    for i, day in enumerate(days):
        cx = 895 + 28 * i
        is_today = day == today
        edge = i in (0, 5)
        wd = fake.WEEKDAYS_SHORT[day.weekday()]
        top_cls = ("t9", "w7") if is_today else ("t9", "w6", "ghost" if edge else "faint")
        place_center(f, label(wd, *top_cls, xalign=0.5), cx, 38.6, 26, 11)
        num_cls = ("t22", "w7", "blue") if is_today else ("t15", "w5", "ghost" if edge else "dim")
        place_center(f, label(f"{day.day:02d}", *num_cls, xalign=0.5), cx, 51.5 if is_today else 50.5, 30, 24)
        if not edge and day.day in fake.event_days(today):
            place_center(f, box("bar-blue"), cx, 61, 3, 3)
    empty = box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
    empty.append(icon("x-office-calendar-symbolic", 13, "dim"))
    empty.append(label("Hôm nay trống lịch", "t12", "w5", "dim", xalign=0.5))
    place_center(f, empty, 934, 103, 180, 36)
