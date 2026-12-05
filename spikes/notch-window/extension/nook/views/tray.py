"""Màn khay tệp 449 × 122 (khung 17,4 s): khung nét đứt nhận thả tệp, nút lịch sử góc phải."""
import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

from ..metrics import VIEW_SIZES  # noqa: E402
from ..ui import box, icon, label, place, place_center  # noqa: E402
from . import Actions  # noqa: E402
from .media_parts import icon_button  # noqa: E402


def build(actions: Actions) -> Gtk.Fixed:
    size = VIEW_SIZES["tray"]
    f = Gtk.Fixed()
    f.set_size_request(size.width, size.height)
    place(f, box("dash"), 8, 26.5, size.width - 16, 87.5)
    hint = box(orientation=Gtk.Orientation.VERTICAL, spacing=5)
    hint.append(icon("folder-download-symbolic", 18, "dim"))
    hint.append(label("Khay tệp", "t12", "w6", "dim", xalign=0.5))
    place_center(f, hint, size.width / 2, 72, 160, 42)
    icon_button(f, "document-open-recent-symbolic", 426, 14.5, 13, 22, ("dim",), "chip-dark")
    return f
