"""Input region của surface (S11): chỉ hình notch và thanh tab nhận click, phần trong suốt cho click xuyên.

Máy chưa có python3-gi-cairo nên PyGObject không truyền được cairo.Region sang GDK; gọi thẳng C qua ctypes.
Code Rust sẽ dùng API chuẩn của gtk4-rs.
"""
import ctypes

import gi

gi.require_version("Gdk", "4.0")
from gi.repository import Gdk  # noqa: E402


class _RectInt(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int)]


_cairo = ctypes.CDLL("libcairo.so.2")
_cairo.cairo_region_create.restype = ctypes.c_void_p
_cairo.cairo_region_union_rectangle.argtypes = [ctypes.c_void_p, ctypes.POINTER(_RectInt)]
_cairo.cairo_region_union_rectangle.restype = ctypes.c_int
_cairo.cairo_region_destroy.argtypes = [ctypes.c_void_p]
_gtk = ctypes.CDLL("libgtk-4.so.1")
_gtk.gdk_surface_set_input_region.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
_capsule_pointer = ctypes.pythonapi.PyCapsule_GetPointer
_capsule_pointer.restype = ctypes.c_void_p
_capsule_pointer.argtypes = [ctypes.py_object, ctypes.c_char_p]

Rect = tuple[float, float, float, float]


def set_input_rects(surface: Gdk.Surface, rects: list[Rect]) -> None:
    """Đặt input region là hợp của các hình chữ nhật (làm tròn ra ngoài để không hụt mép)."""
    region = _cairo.cairo_region_create()
    try:
        for x, y, w, h in rects:
            x0, y0 = int(x), int(y)
            r = _RectInt(x0, y0, int(round(x + w + 0.5)) - x0, int(round(y + h + 0.5)) - y0)
            _cairo.cairo_region_union_rectangle(region, ctypes.byref(r))
        _gtk.gdk_surface_set_input_region(_capsule_pointer(surface.__gpointer__, None), region)
    finally:
        _cairo.cairo_region_destroy(region)
