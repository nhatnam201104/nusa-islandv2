#!/usr/bin/env python3
"""S10 spike client.

--notch  : cửa sổ GTK4 không viền, nền trong suốt, kích thước cố định, vẽ một viên notch đen ở giữa mép trên.
--plain  : một cửa sổ app bình thường, dùng để gây restack / fullscreen trong kịch bản thử.

Spike dùng Python cho nhanh. Code thật sẽ viết bằng Rust (gtk4-rs), cơ chế ghim cửa sổ không phụ thuộc ngôn ngữ.
"""
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, Gtk  # noqa: E402

NOTCH_APP_ID = "io.github.nhatnam201104.NusaIsland.Spike"
PLAIN_APP_ID = "io.github.nhatnam201104.NusaIsland.SpikePlain"
NOTCH_TITLE = "nusa-spike-notch"
PLAIN_TITLE = "nusa-spike-plain"

SURFACE_WIDTH = 480
SURFACE_HEIGHT = 160
PILL_WIDTH = 220
PILL_HEIGHT = 36

CSS = f"""
window.nusa-notch {{ background: none; }}
.nusa-pill {{
  background: #000000;
  color: #ffffff;
  border-radius: 0 0 18px 18px;
  min-width: {PILL_WIDTH}px;
  min-height: {PILL_HEIGHT}px;
}}
window.nusa-plain {{ background: #3a6ea5; color: #ffffff; }}
"""


def install_css() -> None:
    provider = Gtk.CssProvider()
    provider.load_from_string(CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )


def build_notch(app: Gtk.Application) -> Gtk.Window:
    win = Gtk.ApplicationWindow(application=app, title=NOTCH_TITLE)
    win.set_decorated(False)
    win.set_resizable(False)
    win.set_default_size(SURFACE_WIDTH, SURFACE_HEIGHT)
    win.add_css_class("nusa-notch")
    pill = Gtk.Box(halign=Gtk.Align.CENTER, valign=Gtk.Align.START)
    pill.add_css_class("nusa-pill")
    label = Gtk.Label(label="S10", hexpand=True)
    pill.append(label)
    win.set_child(pill)
    return win


def build_plain(app: Gtk.Application) -> Gtk.Window:
    win = Gtk.ApplicationWindow(application=app, title=PLAIN_TITLE)
    win.set_default_size(800, 500)
    win.add_css_class("nusa-plain")
    win.set_child(Gtk.Label(label="plain window (restack / fullscreen probe)"))
    return win


def main(argv: list[str]) -> int:
    mode = argv[1] if len(argv) > 1 else "--notch"
    if mode not in ("--notch", "--plain"):
        print(f"unknown mode {mode!r}", file=sys.stderr)
        return 2
    is_notch = mode == "--notch"
    # --plain có thể chạy nhiều tiến trình cùng lúc, nên tắt cơ chế single-instance của GApplication.
    flags = Gio.ApplicationFlags.DEFAULT_FLAGS if is_notch else Gio.ApplicationFlags.NON_UNIQUE
    app = Gtk.Application(application_id=NOTCH_APP_ID if is_notch else PLAIN_APP_ID, flags=flags)

    def on_activate(application: Gtk.Application) -> None:
        install_css()
        win = build_notch(application) if is_notch else build_plain(application)
        win.present()

    app.connect("activate", on_activate)
    return app.run([argv[0]])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
