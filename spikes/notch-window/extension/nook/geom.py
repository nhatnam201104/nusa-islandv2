"""Dựng struct Graphene/Gsk an toàn trong PyGObject.

Giá trị *trả về* của các hàm init() trên struct trỏ vào bản sao tạm và có thể chứa rác (đã gặp:
RoundedRect.init_from_rect trả về bounds rác, mọi clip bo góc biến mất mà không báo lỗi). Luôn init tại chỗ
rồi dùng chính đối tượng đó.
"""
import gi

gi.require_version("Graphene", "1.0")
gi.require_version("Gsk", "4.0")
from gi.repository import Graphene, Gsk  # noqa: E402


def rect(x: float, y: float, w: float, h: float) -> Graphene.Rect:
    r = Graphene.Rect()
    r.init(x, y, w, h)
    return r


def point(x: float, y: float) -> Graphene.Point:
    p = Graphene.Point()
    p.init(x, y)
    return p


def rounded(x: float, y: float, w: float, h: float, r: float) -> Gsk.RoundedRect:
    rr = Gsk.RoundedRect()
    rr.init_from_rect(rect(x, y, w, h), r)
    return rr
