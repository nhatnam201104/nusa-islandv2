"""Màn lịch 500 × 248 (khung 15,5 s): danh sách sự kiện bên trái, lưới tháng bên phải."""
import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from .. import fake  # noqa: E402
from ..metrics import VIEW_SIZES  # noqa: E402
from ..ui import box, label, place, place_center, place_text, row  # noqa: E402
from . import Actions  # noqa: E402

LEFT_X = 25.5
GRID_X = (272, 303.5, 335, 365, 395.5, 427, 458)
GRID_HEADER_Y = 72.5
GRID_FIRST_ROW_Y = 94.5
GRID_ROW_STEP = 25
WEEKEND_COLUMNS = (5, 6)


def build(actions: Actions) -> Gtk.Fixed:
    size = VIEW_SIZES["calendar"]
    f = Gtk.Fixed()
    f.set_size_request(size.width, size.height)
    today = fake.today()
    _header(f, today)
    _events(f)
    _grid(f, today)
    return f


def _header(f: Gtk.Fixed, today) -> None:
    week = today.isocalendar().week
    head = box(spacing=5)
    head.append(label(fake.WEEKDAYS_SHORT[today.weekday()], "t12", "w8", "red"))
    head.append(label(str(today.day), "t12", "w8"))
    head.append(label(f"TUẦN {week}", "t12", "w7", "red-soft"))
    place_text(f, head, LEFT_X, 48.5, 200, 16)
    place_text(f, label(f"THÁNG {today.month}", "t12", "w8", "red", xalign=1.0), 360, 48.5, 114, 16)
    place_text(f, label("Hôm nay trống lịch", "t12", "w5", "dim"), LEFT_X, 71, 130, 16)
    new = row(label("+  Thêm sự kiện", "t11", "w6", "red"), classes=("chip-red",))
    place(f, new, 152, 61, 88, 20)


def _events(f: Gtk.Fixed) -> None:
    for event, section_y, card_y in zip(fake.EVENTS, (96.5, 155), (107.5, 168)):
        place_text(f, label(event.section, "t10", "w6", "dim", "caps"), LEFT_X, section_y, 214, 13)
        blue = event.is_all_day
        place(f, box("event-blue" if blue else "event"), LEFT_X, card_y, 214.5, 35)
        place(f, box("bar-blue" if blue else "bar-grey"), LEFT_X + 5, card_y + 5, 3, 25)
        title_cls = ("t13", "w7", "blue") if blue else ("t13", "w7")
        place_text(f, label(event.title, *title_cls, ellipsize=True), LEFT_X + 14, card_y + 11.5, 194, 16)
        detail_cls = ("t11", "w5", "blue") if blue else ("t11", "w5", "dim")
        place_text(f, label(event.detail, *detail_cls), LEFT_X + 14, card_y + 25.5, 194, 14)


def _grid(f: Gtk.Fixed, today) -> None:
    for col, (name, x) in enumerate(zip(fake.WEEKDAYS_SHORT, GRID_X)):
        cls = ("t11", "w6", "faint") if col in WEEKEND_COLUMNS else ("t11", "w6")
        place_center(f, label(name, *cls, xalign=0.5), x, GRID_HEADER_Y, 26, 14)
    dots = fake.event_days(today)
    for r, week in enumerate(fake.month_grid(today)):
        y = GRID_FIRST_ROW_Y + r * GRID_ROW_STEP
        for col, day in enumerate(week):
            if day == 0:
                continue
            x = GRID_X[col]
            if day == today.day:
                place_center(f, box("today"), x, y, 21, 21)
                place_center(f, label(str(day), "t13", "w7", xalign=0.5), x, y, 21, 18)
                continue
            cls = ("t13", "w6", "faint") if col in WEEKEND_COLUMNS else ("t13", "w6")
            place_center(f, label(str(day), *cls, xalign=0.5), x, y, 26, 18)
            if day in dots:
                place_center(f, box("bar-grey"), x, y + 9.5, 2.5, 2.5)
