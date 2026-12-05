#!/usr/bin/env python3
"""Cửa sổ app bình thường cho kịch bản headless: thử fullscreen. Chạy tới khi bị kill."""

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

TITLE = "nusa-test-plain"


def on_activate(app: Gtk.Application) -> None:
    win = Gtk.ApplicationWindow(application=app, title=TITLE, default_width=640, default_height=400)
    win.present()


app = Gtk.Application(application_id="io.github.nhatnam201104.NusaTestPlain")
app.connect("activate", on_activate)
app.run(None)
