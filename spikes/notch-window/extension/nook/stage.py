"""Stage: vẽ hình notch theo spring, cắt nội dung theo hình đó, chuyển màn bằng mờ dần, đặt thanh tab.

Nội dung mỗi màn luôn được cấp đúng kích thước đích của nó và căn giữa ở đỉnh surface, nên không bị
dàn lại khi panel đang co giãn. Hình notch (spring) đóng vai trò mặt nạ.
"""
from typing import Callable

import gi

gi.require_version("Gsk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gsk, Gtk  # noqa: E402

from .metrics import (  # noqa: E402
    COLLAPSED, COLLAPSED_EAR, COLLAPSED_RADIUS, CONTENT_FADE_IN_S, CONTENT_FADE_OUT_S, EXPANDED_EAR,
    EXPANDED_RADIUS, SURFACE_HEIGHT, SURFACE_WIDTH, TABBAR_GAP, TABBAR_HEIGHT, VIEW_SIZES,
)
from .geom import point  # noqa: E402
from .shape import Outline, build_path, paint  # noqa: E402
from .spring import Fade, Spring  # noqa: E402
from .tabbar import TabBar  # noqa: E402
from .views import calendar_view, home, music, prompter, tray  # noqa: E402
from .views.collapsed import CollapsedView  # noqa: E402

BUILDERS = {
    "home": home.build,
    "music": music.build_plain,
    "music-output": music.build_output,
    "music-lyrics": music.build_lyrics,
    "music-lyrics-full": music.build_lyrics_full,
    "calendar": calendar_view.build,
    "tray": tray.build,
    "prompter": prompter.build_scroll,
    "prompter-voice": prompter.build_voice,
    "ai": music.build_ai,
    "files": music.build_files,
}
# Thanh tab trượt xuống từ phía trên khi hiện.
TABBAR_SLIDE = 8.0
_FIRST_FRAME_S = 1 / 144

GlassRect = tuple[float, float, float, float, float]


class _Layer:
    """Một màn đang hiện hoặc đang mờ đi."""

    def __init__(self, widget: Gtk.Widget, fade: Fade, is_incoming: bool) -> None:
        self.widget = widget
        self.fade = fade
        self.is_incoming = is_incoming

    @property
    def alpha(self) -> float:
        return self.fade.value if self.is_incoming else 1 - self.fade.value


class Stage(Gtk.Widget):
    def __init__(self, on_glass: Callable[[GlassRect | None], None], on_target: Callable[[], None]) -> None:
        super().__init__()
        self._on_glass = on_glass
        self._on_target = on_target
        self._views: dict[str, Gtk.Widget] = {}
        self.collapsed = CollapsedView(self)
        self.collapsed.widget.set_parent(self)
        self.tabbar = TabBar(self.show)
        self.tabbar.widget.set_parent(self)
        self.tabbar.widget.set_child_visible(False)

        self.is_expanded = False
        self.view = "home"
        self.docked_size: tuple[float, float] | None = None
        self._width = Spring(COLLAPSED.width)
        self._height = Spring(COLLAPSED.height)
        self._ear = Spring(COLLAPSED_EAR)
        self._radius = Spring(COLLAPSED_RADIUS)
        self._glass = Spring(0.0)
        self._tab_alpha = Spring(0.0)
        shown = Fade(0)
        shown.step(1)
        self._layers = [_Layer(self.collapsed.widget, shown, True)]
        self._tick_id = 0
        self._last_frame_s: float | None = None
        self._last_glass: GlassRect | None = None
        self.collapsed.set_animating(True)
        # Dựng sẵn từng màn lúc nhàn rỗi: dựng màn Nook ngay lúc bấm mất ~150 ms (đo trong kịch bản S11),
        # làm input region và animation mở trễ theo.
        self._prebuild = iter(BUILDERS)
        GLib.idle_add(self._prebuild_next, priority=GLib.PRIORITY_LOW)

    # ---------- API cho cửa sổ và các màn ----------

    def show(self, view: str) -> None:
        if view not in BUILDERS:
            raise ValueError(f"unknown view {view!r}")
        self.is_expanded = True
        self.view = view
        self.tabbar.select(view)
        self.tabbar.widget.set_child_visible(True)
        self.collapsed.set_animating(False)
        # Đổi hình đích (và input region) trước, dựng nội dung sau, để click không phải chờ dựng màn.
        self._retarget()
        self._swap_content(self._view_widget(view))

    def collapse(self) -> None:
        if not self.is_expanded:
            return
        self.is_expanded = False
        self.tabbar.widget.set_child_visible(False)
        self.collapsed.set_animating(True)
        self._swap_content(self.collapsed.widget)
        self._retarget()

    def set_docked(self, size: tuple[float, float] | None) -> None:
        self.docked_size = size
        width, height = size or (COLLAPSED.width, COLLAPSED.height)
        self.collapsed.resize(width, height)
        self._retarget()

    def target_outline(self) -> Outline:
        if self.is_expanded:
            size = VIEW_SIZES[self.view]
            return Outline(SURFACE_WIDTH / 2, size.width, size.height, EXPANDED_EAR, EXPANDED_RADIUS, 1.0)
        if self.docked_size:
            w, h = self.docked_size
            return Outline(SURFACE_WIDTH / 2, w, h, 0.0, h / 2, 0.0)
        return Outline(SURFACE_WIDTH / 2, COLLAPSED.width, COLLAPSED.height, COLLAPSED_EAR, COLLAPSED_RADIUS, 0.0)

    def tabbar_rect(self) -> tuple[float, float, float, float] | None:
        """Vị trí đích của thanh tab (toạ độ surface), None khi thu gọn."""
        if not self.is_expanded:
            return None
        width = self._tabbar_width()
        top = VIEW_SIZES[self.view].height + TABBAR_GAP
        return SURFACE_WIDTH / 2 - width / 2, top, width, TABBAR_HEIGHT

    # ---------- GtkWidget ----------

    def do_measure(self, orientation, for_size):
        size = SURFACE_WIDTH if orientation == Gtk.Orientation.HORIZONTAL else SURFACE_HEIGHT
        return size, size, -1, -1

    def do_size_allocate(self, width, height, baseline):
        for layer in self._layers:
            w, h = layer.widget.get_size_request()
            _allocate(layer.widget, width / 2 - w / 2, 0, w, h)
        tab_w = self._tabbar_width()
        tab_y = self._height.value + TABBAR_GAP - (1 - self._tab_alpha.value) * TABBAR_SLIDE
        _allocate(self.tabbar.widget, width / 2 - tab_w / 2, tab_y, tab_w, TABBAR_HEIGHT)

    def do_snapshot(self, snapshot):
        outline = self._outline()
        paint(snapshot, outline)
        snapshot.push_fill(build_path(outline), Gsk.FillRule.WINDING)
        for layer in self._layers:
            alpha = layer.alpha
            if alpha > 0.01:
                snapshot.push_opacity(alpha)
                self.snapshot_child(layer.widget, snapshot)
                snapshot.pop()
        snapshot.pop()
        tab_alpha = min(max(self._tab_alpha.value, 0.0), 1.0)
        if tab_alpha > 0.01 or self.is_expanded:
            snapshot.push_opacity(tab_alpha)
            self.snapshot_child(self.tabbar.widget, snapshot)
            snapshot.pop()

    # ---------- nội bộ ----------

    def _prebuild_next(self) -> bool:
        view = next(self._prebuild, None)
        if view is None:
            return GLib.SOURCE_REMOVE
        self._view_widget(view)
        return GLib.SOURCE_CONTINUE

    def _view_widget(self, view: str) -> Gtk.Widget:
        widget = self._views.get(view)
        if widget is None:
            widget = BUILDERS[view](self)
            widget.set_parent(self)
            widget.set_child_visible(False)
            self._views[view] = widget
        return widget

    def _swap_content(self, widget: Gtk.Widget) -> None:
        current = next((layer for layer in self._layers if layer.is_incoming), None)
        if current is not None and current.widget is widget:
            return
        kept = []
        for layer in self._layers:
            if layer.widget is widget:
                continue
            alpha = layer.alpha
            if alpha > 0.01:
                fade = Fade(CONTENT_FADE_OUT_S)
                fade.step(CONTENT_FADE_OUT_S * (1 - alpha))
                kept.append(_Layer(layer.widget, fade, False))
            else:
                layer.widget.set_child_visible(False)
        widget.set_child_visible(True)
        kept.append(_Layer(widget, Fade(CONTENT_FADE_IN_S, delay_s=CONTENT_FADE_OUT_S * 0.5), True))
        self._layers = kept
        self.queue_allocate()

    def _retarget(self) -> None:
        t = self.target_outline()
        self._width.target = t.width
        self._height.target = t.height
        self._ear.target = t.ear
        self._radius.target = t.radius
        self._glass.target = t.glass
        self._tab_alpha.target = 1.0 if self.is_expanded else 0.0
        self._on_target()
        self._start_ticking()

    def _outline(self) -> Outline:
        return Outline(self.get_width() / 2 or SURFACE_WIDTH / 2, self._width.value, self._height.value,
                       self._ear.value, self._radius.value, min(max(self._glass.value, 0.0), 1.0))

    def _tabbar_width(self) -> float:
        _min, natural, _a, _b = self.tabbar.widget.measure(Gtk.Orientation.HORIZONTAL, -1)
        return natural

    def _springs(self) -> tuple[Spring, ...]:
        return self._width, self._height, self._ear, self._radius, self._glass, self._tab_alpha

    def _start_ticking(self) -> None:
        if not self._tick_id:
            self._last_frame_s = None
            self._tick_id = self.add_tick_callback(self._on_tick)

    def _on_tick(self, _widget, frame_clock) -> bool:
        now = frame_clock.get_frame_time() / 1e6
        dt = _FIRST_FRAME_S if self._last_frame_s is None else now - self._last_frame_s
        self._last_frame_s = now
        for spring in self._springs():
            spring.step(dt)
        for layer in self._layers:
            layer.fade.step(dt)
        self.queue_allocate()
        self.queue_draw()
        self._report_glass()
        is_settled = all(s.is_resting for s in self._springs()) and all(l.fade.is_done for l in self._layers)
        if is_settled:
            self._fade_layers_done()
            self._tick_id = 0
            return GLib.SOURCE_REMOVE
        return GLib.SOURCE_CONTINUE

    def _fade_layers_done(self) -> None:
        for layer in self._layers:
            if not layer.is_incoming:
                layer.widget.set_child_visible(False)
        self._layers = [layer for layer in self._layers if layer.is_incoming]

    def _report_glass(self) -> None:
        o = self._outline().clamped()
        rect = None
        if o.glass > 0.02:
            top = o.glass_top
            rect = tuple(round(v * 2) / 2 for v in (o.left, top, o.width, o.height - top, o.radius))
        if rect != self._last_glass:
            self._last_glass = rect
            self._on_glass(rect)


def _allocate(widget: Gtk.Widget, x: float, y: float, w: float, h: float) -> None:
    transform = Gsk.Transform.new().translate(point(x, y))
    widget.allocate(round(w), round(h), -1, transform)
