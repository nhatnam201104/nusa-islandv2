"""Các phép đo T7 trên phiên thật. Mỗi hàm trả về dict để ghi vào report.json.

Mọi phép so sánh là A/B xen kẽ kiểu ABBA trong cùng phiên (docs/decisions.md, ngân sách hiệu năng):
nền CPU của gnome-shell dao động theo extension khác và terminal, nên không so với số cũ.
"""
import signal
import subprocess
import time
from pathlib import Path

import session
from frames import LATE_CONTENT, SLOW_PAINT, Window, analyze, dispatches, presentations
from procstat import measure, memory_kib, rates, snapshot
from stats import median
from syscap import read_marks

ABBA = (True, False, False, True)
SETTLE_S = 5.0
# Giữ ở dạng mở rộng đủ cho animation 400 ms + fade kính 120 ms. Giữ ở dạng thu gọn ngắn hơn, chỉ cần
# animation đóng xong. Khi mở từ ngoài, extension không đếm giờ ẩn (revealPolicy chưa `revealed`).
HOLD_OPEN_S = 1.0
HOLD_CLOSED_S = 0.8
# Cửa sổ đo mỗi lần animation, tính từ khung đầu tiên: bằng MOTION_DURATION_S trong metrics.rs.
ANIMATION_NS = 400_000_000
SYSPROF_START_S = 10.0
SYSPROF_ARGS = ("sysprof-cli", "--force", "--no-perf", "--no-cpu", "--no-disk", "--no-memory",
                "--no-network", "--no-battery", "--no-decode", "--no-debuginfod", "--no-sysprofd",
                "--gnome-shell")
OPEN = {"t": "open", "reason": "key"}
CLOSE = {"t": "close", "reason": "key"}
CONCEAL = {"t": "reveal", "on": False, "reason": "key"}


def _ensure_extension(on: bool) -> None:
    if session.extension_enabled() != on:
        session.set_extension(on)
    if on:
        session.wait_client()
    time.sleep(SETTLE_S)


def idle_ab(seconds: float) -> dict:
    """CPU/GPU/thức dậy của gnome-shell khi notch ẩn (nhàn rỗi), extension bật so với tắt."""
    blocks = []
    try:
        for on in ABBA:
            _ensure_extension(on)
            procs = {"gnome-shell": session.shell_pid()}
            if on:
                procs["client"] = session.client_pid()
            blocks.append({"extension": on, **measure(procs, seconds)})
    finally:
        _ensure_extension(True)
    on_shell = [b["gnome-shell"] for b in blocks if b["extension"]]
    off_shell = [b["gnome-shell"] for b in blocks if not b["extension"]]
    clients = [b["client"] for b in blocks if b["extension"]]
    return {
        "seconds_per_block": seconds,
        "blocks": blocks,
        "shell_cpu_delta_pct": round(median([b["cpu_pct"] for b in on_shell])
                                     - median([b["cpu_pct"] for b in off_shell]), 3),
        "shell_wakeups_delta_per_s": round(median([b["wakeups_per_s"] for b in on_shell])
                                           - median([b["wakeups_per_s"] for b in off_shell]), 2),
        "client_cpu_pct_max": max(c["cpu_pct"] for c in clients),
        "client_wakeups_per_s_max": max(c["wakeups_per_s"] for c in clients),
    }


class _Sysprof:
    def __init__(self, path: Path) -> None:
        self._log = path.with_suffix(".log")
        with open(self._log, "w") as log:
            self._proc = subprocess.Popen([*SYSPROF_ARGS, str(path)], stdout=log, stderr=subprocess.STDOUT)
        deadline = time.monotonic() + SYSPROF_START_S
        while "Recording" not in self._log.read_text():
            if self._proc.poll() is not None or time.monotonic() > deadline:
                self._proc.kill()
                raise session.SessionError(f"sysprof-cli did not start, see {self._log}")
            time.sleep(0.1)

    def stop(self) -> None:
        self._proc.send_signal(signal.SIGINT)
        if self._proc.wait(timeout=30) != 0:
            raise session.SessionError(f"sysprof-cli exited with {self._proc.returncode}, see {self._log}")


def _cycles(pipe: session.ClientPipe, count: int) -> tuple[list[int], list[int]]:
    opens, closes = [], []
    try:
        for _ in range(count):
            opens.append(pipe.send(OPEN))
            time.sleep(HOLD_OPEN_S)
            closes.append(pipe.send(CLOSE))
            time.sleep(HOLD_CLOSED_S)
    finally:
        pipe.send(CLOSE)
        pipe.send(CONCEAL)
    return opens, closes


def _frame_block(out_dir: Path, name: str, cycles: int, output: str, period_ns: int) -> dict:
    capture = out_dir / f"{name}.syscap"
    pid = session.client_pid()
    if pid is None:
        raise session.SessionError("notch process is not running")
    shell = session.shell_pid()
    recorder = _Sysprof(capture)
    try:
        before = {"gnome-shell": snapshot(shell), "client": snapshot(pid)}
        with session.ClientPipe(pid) as pipe:
            opens, closes = _cycles(pipe, cycles)
        cpu = {"gnome-shell": rates(before["gnome-shell"], snapshot(shell)),
               "client": rates(before["client"], snapshot(pid))}
    finally:
        recorder.stop()
    marks = read_marks(capture)
    present, dispatch = presentations(marks, output), dispatches(marks, output)
    return {
        "capture": capture.name,
        "load": cpu,
        "open": analyze(present, dispatch, [Window(t, ANIMATION_NS) for t in opens], period_ns),
        "close": analyze(present, dispatch, [Window(t, ANIMATION_NS) for t in closes], period_ns),
    }


def frames_ab(out_dir: Path, cycles: int) -> dict:
    """Khung rớt và tải khi mở/đóng liên tục, kính bật so với tắt (thứ tự ABBA)."""
    output, hz = session.primary_output()
    period_ns = round(1e9 / hz)
    original = session.get_glass()
    blocks = []
    try:
        for i, glass in enumerate(ABBA):
            session.set_glass(glass)
            time.sleep(SETTLE_S)
            block = _frame_block(out_dir, f"frames-{i}-glass-{'on' if glass else 'off'}", cycles, output, period_ns)
            blocks.append({"glass": glass, **block})
    finally:
        session.set_glass(original)

    def shell_cpu(glass: bool) -> float:
        return median([b["load"]["gnome-shell"]["cpu_pct"] for b in blocks if b["glass"] == glass])

    return {
        "output": output,
        "refresh_hz": round(hz, 3),
        "cycles_per_block": cycles,
        "blocks": blocks,
        "dropped_total": sum(b[k]["dropped"] for b in blocks for k in ("open", "close")),
        "dropped_by_cause": {cause: sum(b[k]["dropped_by_cause"][cause] for b in blocks for k in ("open", "close"))
                             for cause in (LATE_CONTENT, SLOW_PAINT)},
        "animations": sum(b[k]["windows"] for b in blocks for k in ("open", "close")),
        "windows_without_frames": sum(b[k]["windows_without_frames"] for b in blocks for k in ("open", "close")),
        "dispatch_p99_ms_max": max(b[k]["dispatch_ms"].get("p99", 0) for b in blocks for k in ("open", "close")),
        "shell_cpu_glass_delta_pct": round(shell_cpu(True) - shell_cpu(False), 3),
    }


def rss_growth(cycles: int, every: int) -> dict:
    """RSS của gnome-shell và tiến trình notch sau mỗi `every` chu kỳ mở/đóng."""
    shell, pid = session.shell_pid(), session.client_pid()
    if pid is None:
        raise session.SessionError("notch process is not running")
    samples = [{"cycle": 0, "gnome-shell": memory_kib(shell), "client": memory_kib(pid)}]
    with session.ClientPipe(pid) as pipe:
        for done in range(every, cycles + 1, every):
            _cycles(pipe, every)
            samples.append({"cycle": done, "gnome-shell": memory_kib(shell), "client": memory_kib(pid)})

    def growth(name: str) -> int:
        return samples[-1][name]["VmRSS"] - samples[0][name]["VmRSS"]

    return {"cycles": cycles, "samples": samples,
            "shell_rss_growth_kib": growth("gnome-shell"), "client_rss_growth_kib": growth("client")}
