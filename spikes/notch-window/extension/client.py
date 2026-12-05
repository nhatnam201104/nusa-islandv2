#!/usr/bin/env python3
"""Client cho spike notch-window.

--notch [--glass] : cửa sổ notch (gói nook/): dựng lại bố cục, kích thước và chuyển động từ video tham khảo.
                    --glass: in toạ độ dải kính ra stdout để extension đặt lớp blur phía sau.
                    Lệnh stdin: expand [màn] | tab <màn> | collapse | dock W H | edge
--plain           : một cửa sổ app bình thường, dùng để gây restack / fullscreen trong kịch bản thử.

Spike dùng Python cho nhanh. Code thật sẽ viết bằng Rust (gtk4-rs), cơ chế không phụ thuộc ngôn ngữ.
"""
import sys
from pathlib import Path

# Client chạy bằng `python3 -I` nên thư mục script không có trong sys.path. Gói nook nằm cạnh file này.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import gi  # noqa: E402

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk  # noqa: E402

from nook import theme  # noqa: E402
from nook.window import NookWindow  # noqa: E402

NOTCH_APP_ID = "io.github.nhatnam201104.NusaIsland.Spike"
PLAIN_APP_ID = "io.github.nhatnam201104.NusaIsland.SpikePlain"
PLAIN_TITLE = "nusa-spike-plain"
PLAIN_CSS = "window.nusa-plain { background: #3a6ea5; color: #ffffff; }"


def watch_stdin(handle) -> None:
    """Đọc lệnh từng dòng từ extension qua stdin."""
    channel = GLib.IOChannel.unix_new(sys.stdin.fileno())

    def on_input(source: GLib.IOChannel, condition: GLib.IOCondition) -> bool:
        if condition & (GLib.IOCondition.HUP | GLib.IOCondition.ERR):
            return GLib.SOURCE_REMOVE
        line = source.readline().strip()
        if line:
            try:
                handle(line)
            except Exception as e:  # một lệnh hỏng không được làm chết notch
                print(f"command {line!r} failed: {e!r}", file=sys.stderr, flush=True)
        return GLib.SOURCE_CONTINUE

    GLib.io_add_watch(channel, GLib.PRIORITY_DEFAULT, GLib.IOCondition.IN | GLib.IOCondition.HUP, on_input)


def build_plain(app: Gtk.Application) -> Gtk.Window:
    provider = Gtk.CssProvider()
    provider.load_from_string(PLAIN_CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_USER + 1)
    win = Gtk.ApplicationWindow(application=app, title=PLAIN_TITLE)
    win.set_default_size(800, 500)
    win.add_css_class("nusa-plain")
    win.set_child(Gtk.Label(label="plain window (restack / fullscreen probe)"))
    return win


def main(argv: list[str]) -> int:
    args = argv[1:]
    mode = args[0] if args else "--notch"
    if mode not in ("--notch", "--plain"):
        print(f"unknown mode {mode!r}", file=sys.stderr)
        return 2
    is_notch = mode == "--notch"
    report_glass = "--glass" in args
    # --plain có thể chạy nhiều tiến trình cùng lúc, nên tắt single-instance của GApplication.
    flags = Gio.ApplicationFlags.DEFAULT_FLAGS if is_notch else Gio.ApplicationFlags.NON_UNIQUE
    app = Gtk.Application(application_id=NOTCH_APP_ID if is_notch else PLAIN_APP_ID, flags=flags)

    def on_activate(application: Gtk.Application) -> None:
        if is_notch:
            theme.install()
            notch = NookWindow(application, report_glass)
            watch_stdin(notch.handle)
            notch.present()
        else:
            build_plain(application).present()

    app.connect("activate", on_activate)
    return app.run([argv[0]])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
