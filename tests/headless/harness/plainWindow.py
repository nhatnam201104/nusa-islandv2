#!/usr/bin/env python3
"""Cửa sổ app bình thường cho kịch bản headless. Chạy tới khi bị kill.

Không tham số: cửa sổ trống, dùng thử fullscreen.
`--text`: phóng to, kín chữ đen trên nền trắng, để đo kính có thực sự làm mờ nền phía sau không.
"""

import sys

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

TITLE = "nusa-test-plain"
TEXT_LINE = "NUSA GLASS 0123456789 " * 8
TEXT_CSS = "window.nusa-text { background: #ffffff; } label { color: #000000; font-size: 28px; font-weight: 800; }"


def text_content() -> Gtk.Widget:
    provider = Gtk.CssProvider()
    provider.load_from_string(TEXT_CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER + 1
    )
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    for _ in range(30):
        box.append(Gtk.Label(label=TEXT_LINE, xalign=0))
    return box


def on_activate(app: Gtk.Application) -> None:
    win = Gtk.ApplicationWindow(application=app, title=TITLE, default_width=640, default_height=400)
    if "--text" in sys.argv:
        win.add_css_class("nusa-text")
        win.set_child(text_content())
        win.maximize()
    win.present()


app = Gtk.Application(application_id="io.github.nhatnam201104.NusaTestPlain")
app.connect("activate", on_activate)
app.run(None)
