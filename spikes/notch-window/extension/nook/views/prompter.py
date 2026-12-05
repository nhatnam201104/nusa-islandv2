"""Màn nhắc chữ 571 × 253: chế độ Cuộn (18,5 s) và Giọng nói (21,5 s)."""
from html import escape

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Pango", "1.0")
from gi.repository import Gtk, Pango  # noqa: E402

from .. import fake  # noqa: E402
from ..metrics import VIEW_SIZES  # noqa: E402
from ..ui import box, centered, icon, label, on_click, place, place_center, place_text, row  # noqa: E402
from . import Actions  # noqa: E402
from .media_parts import icon_button  # noqa: E402

TOP_Y, TOP_H = 37.5, 22.5
CARD = (21, 68.5, 527, 129)
BOTTOM_Y = 217.5
# Số ký tự đã đọc (tô mờ) ở chế độ giọng nói.
SPOKEN_CHARS = 9


def build_scroll(actions: Actions) -> Gtk.Fixed:
    f = _frame(actions, is_voice=False)
    hint = box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    hint.append(centered(icon("media-playback-start-symbolic", 10), "chip-dark"))
    hint.get_first_child().set_size_request(18, 18)
    hint.get_first_child().set_halign(Gtk.Align.CENTER)
    hint.append(label(fake.PROMPTER_HINT_TITLE, "t13", "w7", xalign=0.5))
    hint.append(label(fake.PROMPTER_HINT_BODY, "t11", "w5", "dim", xalign=0.5))
    place_center(f, hint, 284, 146, 420, 64)
    place(f, box("divider"), 31, 190, 507, 1)
    place(f, row(icon("media-playback-start-symbolic", 11, "black"), label("Bắt đầu", "t12", "w7", "black"),
                 spacing=5, classes=("chip-white",)), 50.5, BOTTOM_Y - 11.5, 78, 23)
    for text, cx, cls in (("−", 373, ("t13", "w6", "dim")), ("1.0×", 414.5, ("t12", "w7")),
                          ("+", 441, ("t13", "w6", "dim"))):
        place_center(f, label(text, *cls, xalign=0.5), cx, BOTTOM_Y, 30, 16)
    place_center(f, icon("preferences-system-time-symbolic", 10, "dim"), 394, BOTTOM_Y, 12, 12)
    return f


def build_voice(actions: Actions) -> Gtk.Fixed:
    f = _frame(actions, is_voice=True)
    text = label("", "t17", "w7", wrap=True)
    spoken, rest = fake.PROMPTER_TEXT[:SPOKEN_CHARS], fake.PROMPTER_TEXT[SPOKEN_CHARS:]
    text.set_markup(f'<span alpha="45%">{escape(spoken)}</span>{escape(rest)}')
    text.set_yalign(0.0)
    # Gtk.Fixed cấp cho con kích thước tự nhiên, nên giới hạn số dòng ở chính label (dòng 3 bị đáy thẻ cắt dở).
    text.set_lines(3)
    text.set_ellipsize(Pango.EllipsizeMode.END)
    place(f, text, 39.5, 127.5, 495, 70)
    place(f, row(icon("audio-input-microphone-symbolic", 11, "black"), label("Đang nghe", "t12", "w7", "black"),
                 spacing=5, classes=("chip-yellow",)), 51.5, BOTTOM_Y - 11.5, 85, 23)
    place_text(f, label("· · · · · · · ·", "t9", "w5", "ghost"), 140, BOTTOM_Y, 66, 12)
    place_text(f, label("Đang chờ giọng nói…", "t11", "w5", "faint"), 211, BOTTOM_Y, 160, 14)
    return f


def _frame(actions: Actions, is_voice: bool) -> Gtk.Fixed:
    size = VIEW_SIZES["prompter"]
    f = Gtk.Fixed()
    f.set_size_request(size.width, size.height)
    doc = row(icon("text-x-generic-symbolic", 11, "dim"), label(fake.PROMPTER_DOC, "t12", "w7"),
              icon("pan-down-symbolic", 10, "dim"), spacing=6, classes=("chip-dark",))
    place(f, doc, 21, TOP_Y, 151, TOP_H)
    _mode_switch(f, actions, is_voice)
    icon_button(f, "changes-prevent-symbolic", 536.5, 48.5, 11, 23.5, ("blue",), "chip-blue")
    place(f, box("card"), *CARD)
    place_center(f, label("▸", "t9", "ghost", xalign=0.5), 26, 129, 8, 10)
    icon_button(f, "go-first-symbolic", 32, BOTTOM_Y, 12, 22, ("dim",))
    for text, cx, cls in (("AA", 493.5, ("t9", "w7", "dim")), ("1/3", 512, ("t12", "w7")),
                          ("+", 537, ("t13", "w6", "dim"))):
        place_center(f, label(text, *cls, xalign=0.5), cx, BOTTOM_Y, 26, 16)
    return f


def _mode_switch(f: Gtk.Fixed, actions: Actions, is_voice: bool) -> None:
    x, w = 393, 122
    place(f, box("chip-dark"), x, TOP_Y, w, TOP_H)
    halves = ((False, "view-list-bullet-symbolic", "Cuộn", x + 2), (True, "audio-input-microphone-symbolic",
                                                                     "Giọng", x + w / 2))
    for voice, icon_name, text, hx in halves:
        is_selected = voice == is_voice
        colors = ("black",) if is_selected else ("dim",)
        part = row(icon(icon_name, 11, *colors), label(text, "t12", "w7", *colors), spacing=5,
                   classes=("chip-white",) if is_selected else ())
        place(f, part, hx, TOP_Y + 2, w / 2 - 2, TOP_H - 4)
        if not is_selected:
            on_click(part, lambda v=voice: actions.show("prompter-voice" if v else "prompter"))
