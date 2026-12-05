"""Cửa sổ notch: surface trong suốt cố định, Stage bên trong, input region theo hình đích, lệnh stdin.

Giao thức stdout (extension đọc khi spawn với --glass):
  glass X Y W H R   dải kính hiện tại, toạ độ surface (pt). Extension đặt lớp blur đúng chỗ đó.
  glass none        không có kính (thu gọn).
Các dòng khác (state/view/dock) chỉ để ghi log.
"""
import sys

import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

from .metrics import COLLAPSE_DELAY_MS, SURFACE_HEIGHT, SURFACE_WIDTH  # noqa: E402
from .region import set_input_rects  # noqa: E402
from .stage import BUILDERS, Stage  # noqa: E402

TITLE = "nusa-spike-notch"


class NookWindow:
    def __init__(self, app: Gtk.Application, report_glass: bool) -> None:
        self._report_glass = report_glass
        self._is_glass_muted = False  # chỉ để đo S12: lệnh stdin "glass off" tạm bỏ lớp kính
        self._glass_rect = None
        self._collapse_timer = 0
        # Chỉ tự thu gọn khi người dùng mở bằng chuột; lệnh stdin (kịch bản) giữ nguyên trạng thái.
        self._auto_collapse = False
        self.window = Gtk.ApplicationWindow(application=app, title=TITLE)
        self.window.set_decorated(False)
        self.window.set_resizable(False)
        self.window.set_default_size(SURFACE_WIDTH, SURFACE_HEIGHT)
        self.window.add_css_class("nook")
        # Theme tô nền cho class .background (MacTahoe: màu đặc khi :backdrop). Bỏ để không selector nào khớp.
        self.window.remove_css_class("background")
        self.stage = Stage(on_glass=self._on_glass, on_target=self._apply_input_region)
        self.window.set_child(self.stage)

        click = Gtk.GestureClick()
        click.connect("pressed", lambda *_: self._on_user_press())
        click.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        self.window.add_controller(click)
        motion = Gtk.EventControllerMotion()
        motion.connect("enter", lambda *_: self._cancel_collapse())
        motion.connect("leave", lambda *_: self._schedule_collapse())
        self.window.add_controller(motion)
        self.window.connect("realize", self._on_realize)

    def present(self) -> None:
        self.window.present()

    # ---------- lệnh từ extension / kịch bản ----------

    def handle(self, line: str) -> None:
        parts = line.split()
        if not parts:
            return
        cmd, args = parts[0], parts[1:]
        if cmd == "expand":
            self._auto_collapse = False
            self._show(args[0] if args else "home")
        elif cmd in ("tab", "view") and args:
            self._auto_collapse = False
            self._show(args[0])
        elif cmd == "collapse":
            self.stage.collapse()
            print("state collapsed", flush=True)
        elif cmd == "edge":
            self.stage.set_docked(None)
            print("dock edge", flush=True)
        elif cmd == "bars" and args in (["on"], ["off"]):
            # Chỉ để đo: bật/tắt sóng nhạc ở dạng thu gọn (measure-live.py A/B).
            self.stage.collapsed.set_animating(args[0] == "on")
            print(f"bars {args[0]}", flush=True)
        elif cmd == "glass" and args in (["on"], ["off"]) and self._report_glass:
            # Chỉ để đo S12: bỏ/đặt lại lớp kính mà không khởi động lại client.
            self._is_glass_muted = args[0] == "off"
            self._print_glass(None if self._is_glass_muted else self._glass_rect)
        elif cmd == "dock" and len(args) == 2 and all(a.isdigit() for a in args):
            self.stage.set_docked((int(args[0]), int(args[1])))
            print(f"dock {args[0]}x{args[1]}", flush=True)
        else:
            print(f"unknown command {line!r}", file=sys.stderr, flush=True)

    def _show(self, view: str) -> None:
        if view not in BUILDERS:
            print(f"unknown view {view!r}", file=sys.stderr, flush=True)
            return
        self.stage.show(view)
        print(f"state expanded view {view}", flush=True)

    # ---------- chuột ----------

    def _on_user_press(self) -> None:
        self._cancel_collapse()
        if not self.stage.is_expanded:
            self._auto_collapse = True
            # Click vào notch thu gọn do CollapsedView xử lý (mở màn chính).

    def _schedule_collapse(self) -> None:
        if not (self.stage.is_expanded and self._auto_collapse) or self._collapse_timer:
            return
        self._collapse_timer = GLib.timeout_add(COLLAPSE_DELAY_MS, self._collapse_now)

    def _cancel_collapse(self) -> None:
        if self._collapse_timer:
            GLib.source_remove(self._collapse_timer)
            self._collapse_timer = 0

    def _collapse_now(self) -> bool:
        self._collapse_timer = 0
        self.stage.collapse()
        print("state collapsed", flush=True)
        return GLib.SOURCE_REMOVE

    # ---------- surface ----------

    def _on_realize(self, _window: Gtk.Window) -> None:
        # GTK có thể đặt lại input region sau mỗi lần layout, nên áp lại mỗi lần.
        self.window.get_surface().connect("layout", lambda *_: self._apply_input_region())
        self._apply_input_region()

    def _apply_input_region(self) -> None:
        surface = self.window.get_surface()
        if surface is None:
            return
        o = self.stage.target_outline()
        rects = [(o.left - o.ear, 0, o.width + 2 * o.ear, o.height)]
        tab = self.stage.tabbar_rect()
        if tab is not None:
            rects.append(tab)
        set_input_rects(surface, rects)

    def _on_glass(self, rect) -> None:
        self._glass_rect = rect
        if not self._report_glass or self._is_glass_muted:
            return
        self._print_glass(rect)

    def _print_glass(self, rect) -> None:
        if rect is None:
            print("glass none", flush=True)
        else:
            print("glass " + " ".join(f"{v:g}" for v in rect), flush=True)
