"""Khung rớt trong lúc animation, tính từ mốc FrameClock của Mutter.

Notch chỉ gây damage trên màn hình của nó, nên trong lúc animation mỗi khung client vẽ kịp là một
lần `presented` trên output đó. Client vẽ trễ thì khung đó không có damage, compositor không vẽ,
và khoảng cách giữa hai lần `presented` giãn ra: một chỉ số bắt được trễ ở cả client lẫn compositor.
"""
import re
from collections.abc import Sequence
from dataclasses import dataclass

from stats import summarize
from syscap import Mark

PRESENTED = "Clutter::FrameClock::presented()"
DISPATCH = "Clutter::FrameClock::dispatch()"
# Khoảng cách lớn hơn 1,5 chu kỳ quét nghĩa là ít nhất một khung bị lỡ.
DROP_FACTOR = 1.5

_PRESENTED_RE = re.compile(r"^(?P<output>[^,]+), presentation (?:will be (?P<later>\d+) µs later"
                           r"|was (?P<earlier>\d+) µs earlier)")
NS_PER_US = 1_000
NS_PER_MS = 1_000_000
# Lần dựng khung ngắn hơn mức này là không vẽ gì (chỉ cập nhật con trỏ hoặc không có damage).
PAINT_MIN_NS = 300_000
# Dựng khung + đẩy lên KMS mất khoảng 1,5–2,5 ms (đo trên eDP-1): bắt đầu muộn hơn vblank − 2 ms là trễ.
LATE_MARGIN_NS = 2_000_000
LATE_CONTENT = "late_content"
SLOW_PAINT = "slow_paint"


@dataclass(frozen=True)
class Window:
    """Một lần animation: tính từ khung đầu tiên hiện ra sau `start_ns`, kéo dài `length_ns`."""

    start_ns: int
    length_ns: int


def _output_of(message: str) -> str:
    return message.split(",", 1)[0]


def presentations(marks: Sequence[Mark], output: str) -> list[int]:
    """Thời điểm (ns, CLOCK_MONOTONIC) từng khung lên màn hình `output`, đã sắp xếp."""
    times = []
    for m in marks:
        if m.name != PRESENTED:
            continue
        match = _PRESENTED_RE.match(m.message)
        if not match or match["output"] != output:
            continue
        if match["later"] is not None:
            times.append(m.time_ns + int(match["later"]) * NS_PER_US)
        else:
            times.append(m.time_ns - int(match["earlier"]) * NS_PER_US)
    return sorted(times)


def dispatches(marks: Sequence[Mark], output: str) -> list[tuple[int, int]]:
    """(lúc bắt đầu, thời lượng) mỗi lần compositor dựng khung cho `output`, đơn vị ns."""
    return [(m.time_ns, m.duration_ns) for m in marks
            if m.name == DISPATCH and _output_of(m.message) == output]


def classify_drop(prev_ns: int, next_ns: int, dispatch: Sequence[tuple[int, int]], period_ns: int) -> str:
    """Vì sao giữa hai khung `prev_ns` và `next_ns` có khung bị lỡ.

    - `late_content`: compositor không có gì mới để vẽ tới sát vblank (client commit trễ, hoặc buffer
      chưa sẵn sàng). Lần dựng khung đầu tiên có vẽ thật bắt đầu muộn hơn vblank − `LATE_MARGIN_NS`.
    - `slow_paint`: compositor bắt đầu dựng khung kịp nhưng vẽ quá lâu nên lỡ vblank.
    """
    paints = [t for t, d in dispatch if prev_ns < t < next_ns and d >= PAINT_MIN_NS]
    if not paints or paints[0] > prev_ns + period_ns - LATE_MARGIN_NS:
        return LATE_CONTENT
    return SLOW_PAINT


def analyze(present_ns: Sequence[int], dispatch: Sequence[tuple[int, int]],
            windows: Sequence[Window], period_ns: int) -> dict:
    intervals, first_frame, durations, drops = [], [], [], []
    frames = empty = 0
    for w in windows:
        first = next((t for t in present_ns if t >= w.start_ns), None)
        if first is None or first - w.start_ns > w.length_ns:
            empty += 1
            continue
        end = first + w.length_ns
        inside = [t for t in present_ns if first <= t <= end]
        frames += len(inside)
        first_frame.append((first - w.start_ns) / NS_PER_MS)
        for a, b in zip(inside, inside[1:]):
            intervals.append((b - a) / NS_PER_MS)
            if b - a > DROP_FACTOR * period_ns:
                drops.append({"at_ms": round((a - first) / NS_PER_MS, 1), "gap_ms": round((b - a) / NS_PER_MS, 2),
                              "cause": classify_drop(a, b, dispatch, period_ns)})
        durations += [d / NS_PER_MS for t, d in dispatch if first - period_ns <= t <= end]
    budget_ms = period_ns / NS_PER_MS
    return {
        "windows": len(windows),
        "windows_without_frames": empty,
        "frames": frames,
        "dropped": len(drops),
        "dropped_by_cause": {c: sum(1 for d in drops if d["cause"] == c) for c in (LATE_CONTENT, SLOW_PAINT)},
        "drops": drops,
        "period_ms": round(budget_ms, 3),
        "first_frame_ms": summarize(first_frame),
        "interval_ms": summarize(intervals),
        "dispatch_ms": summarize(durations),
        "dispatch_over_budget": sum(1 for d in durations if d > budget_ms),
    }
