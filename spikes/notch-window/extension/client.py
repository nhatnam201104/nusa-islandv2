#!/usr/bin/env python3
"""Client cho spike notch-window (S10 + S11).

--notch : cửa sổ GTK4 không viền, nền trong suốt, kích thước cố định. Vẽ một viên notch đen ở giữa mép trên.
          Input region co theo đúng hình notch để click xuyên qua phần trong suốt (S11).
          Đổi trạng thái thu gọn/mở rộng bằng click vào notch, hoặc lệnh "expand"/"collapse" qua stdin.
--plain : một cửa sổ app bình thường, dùng để gây restack / fullscreen trong kịch bản thử.

Spike dùng Python cho nhanh. Code thật sẽ viết bằng Rust (gtk4-rs), cơ chế không phụ thuộc ngôn ngữ.
"""
import ctypes
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk  # noqa: E402

NOTCH_APP_ID = "io.github.nhatnam201104.NusaIsland.Spike"
PLAIN_APP_ID = "io.github.nhatnam201104.NusaIsland.SpikePlain"
NOTCH_TITLE = "nusa-spike-notch"
PLAIN_TITLE = "nusa-spike-plain"

SURFACE_WIDTH = 480
SURFACE_HEIGHT = 160
COLLAPSED_SIZE = (220, 36)
EXPANDED_SIZE = (440, 140)
COLLAPSED_LABEL = "S10 · S11"

CSS = f"""
window.nusa-notch {{ background: none; }}
.nusa-pill {{
  background: #000000;
  color: #ffffff;
  border-radius: 0 0 18px 18px;
  min-width: {COLLAPSED_SIZE[0]}px;
  min-height: {COLLAPSED_SIZE[1]}px;
}}
.nusa-pill.expanded {{
  border-radius: 0 0 28px 28px;
  min-width: {EXPANDED_SIZE[0]}px;
  min-height: {EXPANDED_SIZE[1]}px;
}}
window.nusa-plain {{ background: #3a6ea5; color: #ffffff; }}
"""


def install_css() -> None:
    provider = Gtk.CssProvider()
    provider.load_from_string(CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )


# --- input region qua ctypes ---
# Máy chưa có python3-gi-cairo nên PyGObject không truyền được cairo.Region sang GDK.
# Spike gọi thẳng gdk_surface_set_input_region. Code Rust dùng API chuẩn của gtk4-rs.


class _CairoRectInt(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int)]


_libcairo = ctypes.CDLL("libcairo.so.2")
_libcairo.cairo_region_create_rectangle.restype = ctypes.c_void_p
_libcairo.cairo_region_create_rectangle.argtypes = [ctypes.POINTER(_CairoRectInt)]
_libcairo.cairo_region_destroy.argtypes = [ctypes.c_void_p]
_libgtk = ctypes.CDLL("libgtk-4.so.1")
_libgtk.gdk_surface_set_input_region.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
_capsule_pointer = ctypes.pythonapi.PyCapsule_GetPointer
_capsule_pointer.restype = ctypes.c_void_p
_capsule_pointer.argtypes = [ctypes.py_object, ctypes.c_char_p]


def set_input_rect(surface: Gdk.Surface, x: int, y: int, width: int, height: int) -> None:
    region = _libcairo.cairo_region_create_rectangle(ctypes.byref(_CairoRectInt(x, y, width, height)))
    try:
        _libgtk.gdk_surface_set_input_region(_capsule_pointer(surface.__gpointer__, None), region)
    finally:
        _libcairo.cairo_region_destroy(region)


def notch_rect(is_expanded: bool) -> tuple[int, int, int, int]:
    width, height = EXPANDED_SIZE if is_expanded else COLLAPSED_SIZE
    return ((SURFACE_WIDTH - width) // 2, 0, width, height)


class NotchWindow:
    """Cửa sổ notch kích thước cố định. Chỉ phần notch nhận input."""

    def __init__(self, app: Gtk.Application) -> None:
        self.is_expanded = False
        self.window = Gtk.ApplicationWindow(application=app, title=NOTCH_TITLE)
        self.window.set_decorated(False)
        self.window.set_resizable(False)
        self.window.set_default_size(SURFACE_WIDTH, SURFACE_HEIGHT)
        self.window.add_css_class("nusa-notch")

        self.pill = Gtk.Box(halign=Gtk.Align.CENTER, valign=Gtk.Align.START)
        self.pill.add_css_class("nusa-pill")
        self.label = Gtk.Label(label=COLLAPSED_LABEL, hexpand=True)
        self.pill.append(self.label)
        self.window.set_child(self.pill)

        click = Gtk.GestureClick()
        click.connect("released", lambda *_: self.set_expanded(not self.is_expanded))
        self.pill.add_controller(click)

        self.window.connect("realize", self._on_realize)

    def _on_realize(self, _window: Gtk.Window) -> None:
        # GTK có thể tự đặt lại input region sau mỗi lần layout, nên áp lại mỗi lần.
        self.window.get_surface().connect("layout", lambda *_: self._apply_input_region())
        self._apply_input_region()

    def _apply_input_region(self) -> None:
        surface = self.window.get_surface()
        if surface is not None:
            set_input_rect(surface, *notch_rect(self.is_expanded))

    def set_expanded(self, is_expanded: bool) -> None:
        self.is_expanded = is_expanded
        if is_expanded:
            self.pill.add_css_class("expanded")
        else:
            self.pill.remove_css_class("expanded")
        self.label.set_label("expanded" if is_expanded else COLLAPSED_LABEL)
        self._apply_input_region()
        print(f"state {'expanded' if is_expanded else 'collapsed'}", flush=True)


def watch_stdin(notch: NotchWindow) -> None:
    """Nhận lệnh từ extension qua stdin: expand | collapse."""
    channel = GLib.IOChannel.unix_new(sys.stdin.fileno())

    def on_input(source: GLib.IOChannel, condition: GLib.IOCondition) -> bool:
        if condition & (GLib.IOCondition.HUP | GLib.IOCondition.ERR):
            return GLib.SOURCE_REMOVE
        line = source.readline().strip()
        if line == "expand":
            notch.set_expanded(True)
        elif line == "collapse":
            notch.set_expanded(False)
        elif line:
            print(f"unknown command {line!r}", file=sys.stderr, flush=True)
        return GLib.SOURCE_CONTINUE

    GLib.io_add_watch(channel, GLib.PRIORITY_DEFAULT, GLib.IOCondition.IN | GLib.IOCondition.HUP, on_input)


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
    # --plain có thể chạy nhiều tiến trình cùng lúc, nên tắt single-instance của GApplication.
    flags = Gio.ApplicationFlags.DEFAULT_FLAGS if is_notch else Gio.ApplicationFlags.NON_UNIQUE
    app = Gtk.Application(application_id=NOTCH_APP_ID if is_notch else PLAIN_APP_ID, flags=flags)

    def on_activate(application: Gtk.Application) -> None:
        install_css()
        if is_notch:
            notch = NotchWindow(application)
            watch_stdin(notch)
            notch.window.present()
        else:
            build_plain(application).present()

    app.connect("activate", on_activate)
    return app.run([argv[0]])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
