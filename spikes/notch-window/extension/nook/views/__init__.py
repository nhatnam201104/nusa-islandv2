"""Các màn của notch. Mỗi hàm build_* trả về Gtk.Fixed đúng kích thước panel, toạ độ tính từ mép trái thân panel."""
from typing import Protocol


class Actions(Protocol):
    """Những gì một màn được phép yêu cầu từ Stage."""

    def show(self, view: str) -> None: ...

    def collapse(self) -> None: ...
