"""Test phần thuần dữ liệu của bộ đo T7: đọc file sysprof và tính khung rớt.

Chạy: python3 -m unittest discover -s tests/tools
"""
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools" / "perf"))

from frames import Window, analyze, classify_drop, dispatches, presentations  # noqa: E402
from stats import percentile, summarize  # noqa: E402
from syscap import HEADER_SIZE, MAGIC, Mark, SyscapError, read_marks  # noqa: E402

MS = 1_000_000


def header() -> bytes:
    return struct.pack("<II", MAGIC, 1 | (1 << 8)).ljust(HEADER_SIZE, b"\0")


def frame(kind: int, time_ns: int, body: bytes, pid: int = 42) -> bytes:
    length = 24 + len(body)
    padded = (length + 7) // 8 * 8
    raw = struct.pack("<HhiqII", padded, 0, pid, time_ns, kind, 0) + body
    return raw.ljust(padded, b"\0")


def mark(time_ns: int, name: str, message: str, duration_ns: int = 0, group: str = "Compositor") -> bytes:
    body = struct.pack("<q", duration_ns) + group.encode().ljust(24, b"\0") + name.encode().ljust(40, b"\0")
    return frame(10, time_ns, body + message.encode() + b"\0")


def write(tmp: Path, *frames: bytes) -> Path:
    path = tmp / "t.syscap"
    path.write_bytes(header() + b"".join(frames))
    return path


def present(t_ns: int, output: str = "eDP-1", later_us: int = 0) -> Mark:
    msg = f"{output}, presentation will be {later_us} µs later, KMS update ready at 1 µs"
    return Mark(t_ns, 0, "Compositor", "Clutter::FrameClock::presented()", msg, 1)


class SyscapTest(unittest.TestCase):
    def setUp(self) -> None:
        self._dir = tempfile.TemporaryDirectory()
        self.tmp = Path(self._dir.name)

    def tearDown(self) -> None:
        self._dir.cleanup()

    def test_reads_marks_and_skips_other_frames(self) -> None:
        path = write(self.tmp,
                     frame(3, 5, b"\0" * 40),
                     mark(10, "Clutter::FrameClock::dispatch()", "eDP-1, dispatched 3 µs late", 2 * MS),
                     mark(20, "Clutter::FrameClock::presented()", "DP-2, presentation was 1 µs earlier"))
        marks = read_marks(path)
        self.assertEqual(len(marks), 2)
        self.assertEqual(marks[0], Mark(10, 2 * MS, "Compositor", "Clutter::FrameClock::dispatch()",
                                        "eDP-1, dispatched 3 µs late", 42))
        self.assertEqual(marks[1].message, "DP-2, presentation was 1 µs earlier")

    def test_rejects_wrong_magic(self) -> None:
        path = self.tmp / "bad.syscap"
        path.write_bytes(b"\0" * HEADER_SIZE)
        with self.assertRaises(SyscapError):
            read_marks(path)

    def test_rejects_truncated_frame(self) -> None:
        path = write(self.tmp, mark(10, "x", "y")[:-8])
        with self.assertRaises(SyscapError):
            read_marks(path)


class FramesTest(unittest.TestCase):
    def test_presentation_time_applies_later_and_earlier_offsets(self) -> None:
        marks = [
            present(100_000, later_us=50),
            Mark(200_000, 0, "Compositor", "Clutter::FrameClock::presented()",
                 "eDP-1, presentation was 30 µs earlier, KMS update ready at 1 µs", 1),
            present(300_000, output="DP-2"),
        ]
        self.assertEqual(presentations(marks, "eDP-1"), [150_000, 170_000])

    def test_dispatches_filter_by_output(self) -> None:
        marks = [
            Mark(5, 3 * MS, "Compositor", "Clutter::FrameClock::dispatch()", "eDP-1, dispatched 1 µs late", 1),
            Mark(6, 9 * MS, "Compositor", "Clutter::FrameClock::dispatch()", "DP-2, dispatched 1 µs late", 1),
        ]
        self.assertEqual(dispatches(marks, "eDP-1"), [(5, 3 * MS)])

    def test_counts_dropped_frames_inside_window_only(self) -> None:
        period = 7 * MS
        # 5 khung đều, 1 khoảng hở gấp đôi (rớt 1 khung), rồi khung ngoài cửa sổ.
        times = [10 * MS + i * period for i in range(5)]
        times += [times[-1] + 2 * period, times[-1] + 3 * period, 500 * MS]
        result = analyze(times, [], [Window(start_ns=9 * MS, length_ns=100 * MS)], period)
        self.assertEqual(result["frames"], 7)
        self.assertEqual(result["dropped"], 1)
        self.assertEqual(result["windows_without_frames"], 0)
        self.assertAlmostEqual(result["first_frame_ms"]["max"], 1.0)
        self.assertAlmostEqual(result["interval_ms"]["max"], 14.0)

    def test_drop_cause_late_content_when_paint_starts_near_vblank(self) -> None:
        period = 7 * MS
        late = [(6 * MS, 2 * MS)]  # vẽ thật nhưng bắt đầu 1 ms trước vblank
        self.assertEqual(classify_drop(0, 14 * MS, late, period), "late_content")
        self.assertEqual(classify_drop(0, 14 * MS, [], period), "late_content")
        noop = [(1 * MS, 50_000)]  # dựng khung rỗng không tính
        self.assertEqual(classify_drop(0, 14 * MS, noop, period), "late_content")

    def test_drop_cause_slow_paint_when_paint_starts_early(self) -> None:
        self.assertEqual(classify_drop(0, 14 * MS, [(2 * MS, 6 * MS)], 7 * MS), "slow_paint")

    def test_drop_details_record_position_and_cause(self) -> None:
        period = 7 * MS
        times = [0, 7 * MS, 21 * MS]
        result = analyze(times, [(8 * MS, 1 * MS)], [Window(0, 100 * MS)], period)
        self.assertEqual(result["drops"], [{"at_ms": 7.0, "gap_ms": 14.0, "cause": "slow_paint"}])
        self.assertEqual(result["dropped_by_cause"], {"late_content": 0, "slow_paint": 1})

    def test_window_without_frames_is_reported(self) -> None:
        result = analyze([], [], [Window(start_ns=0, length_ns=10 * MS)], 7 * MS)
        self.assertEqual(result["windows_without_frames"], 1)
        self.assertEqual(result["frames"], 0)

    def test_dispatch_durations_inside_windows(self) -> None:
        d = [(1 * MS, 2 * MS), (3 * MS, 4 * MS), (50 * MS, 9 * MS)]
        result = analyze([1 * MS], d, [Window(start_ns=0, length_ns=10 * MS)], 7 * MS)
        self.assertEqual(result["dispatch_ms"]["count"], 2)
        self.assertAlmostEqual(result["dispatch_ms"]["max"], 4.0)
        self.assertEqual(result["dispatch_over_budget"], 0)


class StatsTest(unittest.TestCase):
    def test_percentile_nearest_rank(self) -> None:
        values = list(range(1, 101))
        self.assertEqual(percentile(values, 50), 50)
        self.assertEqual(percentile(values, 99), 99)
        self.assertEqual(percentile([3.0], 99), 3.0)

    def test_summarize_empty(self) -> None:
        self.assertEqual(summarize([]), {"count": 0})


if __name__ == "__main__":
    unittest.main()
