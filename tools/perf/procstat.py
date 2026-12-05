"""Đo CPU, GPU render, RSS và số lần thức dậy của một tiến trình qua /proc, không cần root.

- CPU: utime + stime trong /proc/<pid>/stat (cộng mọi thread).
- GPU: DRM fdinfo `drm-engine-render` (ns tích luỹ theo DRM client). Nhiều fd dup cùng trỏ một client,
  nên mỗi (pdev, client-id) chỉ tính một lần, lấy giá trị lớn nhất.
- Thức dậy: tổng context switch (tự nguyện + bị ép) của mọi thread. Đây là xấp xỉ trên của wakeup.
- RSS: VmRSS và RssAnon trong /proc/<pid>/status.
"""
import os
import subprocess
import time
from dataclasses import dataclass

CLK_TCK = os.sysconf("SC_CLK_TCK")
KIB = 1024


def pids(*pgrep_args: str) -> list[int]:
    out = subprocess.run(["pgrep", "-u", str(os.getuid()), *pgrep_args],
                         capture_output=True, text=True, check=False)
    return [int(p) for p in out.stdout.split()]


def cpu_ticks(pid: int) -> int:
    with open(f"/proc/{pid}/stat") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def _status(path: str) -> dict[str, str]:
    with open(path) as f:
        return dict(line.split(":", 1) for line in f if ":" in line)


def context_switches(pid: int) -> int:
    total = 0
    for tid in os.listdir(f"/proc/{pid}/task"):
        try:
            s = _status(f"/proc/{pid}/task/{tid}/status")
        except OSError:
            continue  # thread vừa kết thúc
        total += int(s["voluntary_ctxt_switches"]) + int(s["nonvoluntary_ctxt_switches"])
    return total


def memory_kib(pid: int) -> dict[str, int]:
    s = _status(f"/proc/{pid}/status")
    return {key: int(s[key].split()[0]) for key in ("VmRSS", "RssAnon")}


def render_ns(pid: int) -> dict[str, int]:
    """{pdev: ns render} cộng qua các DRM client riêng biệt của tiến trình."""
    per_client: dict[tuple[str, str], int] = {}
    fd_dir = f"/proc/{pid}/fdinfo"
    for fd in os.listdir(fd_dir):
        try:
            with open(os.path.join(fd_dir, fd)) as f:
                text = f.read()
        except OSError:
            continue
        if "drm-client-id" not in text:
            continue
        info = dict(line.split(":", 1) for line in text.splitlines() if ":" in line)
        key = (info.get("drm-pdev", "?").strip(), info["drm-client-id"].strip())
        ns = int(info.get("drm-engine-render", "0 ns").split()[0])
        per_client[key] = max(per_client.get(key, 0), ns)
    totals: dict[str, int] = {}
    for (pdev, _), ns in per_client.items():
        totals[pdev] = totals.get(pdev, 0) + ns
    return totals


@dataclass(frozen=True)
class Snapshot:
    at: float
    ticks: int
    switches: int
    render: dict[str, int]


def snapshot(pid: int) -> Snapshot:
    return Snapshot(time.monotonic(), cpu_ticks(pid), context_switches(pid), render_ns(pid))


def rates(before: Snapshot, after: Snapshot) -> dict:
    elapsed = after.at - before.at
    if elapsed <= 0:
        raise ValueError("snapshots must be taken in order")
    gpu = sum(after.render.get(k, 0) - before.render.get(k, 0) for k in after.render)
    return {
        "cpu_pct": round(100 * (after.ticks - before.ticks) / CLK_TCK / elapsed, 3),
        "gpu_render_pct": round(100 * gpu / 1e9 / elapsed, 3),
        "wakeups_per_s": round((after.switches - before.switches) / elapsed, 2),
    }


def measure(procs: dict[str, int], seconds: float) -> dict:
    """Tốc độ CPU/GPU/thức dậy của từng tiến trình trong `seconds` giây, kèm RSS lúc cuối."""
    before = {name: snapshot(pid) for name, pid in procs.items()}
    time.sleep(seconds)
    return {name: {**rates(before[name], snapshot(pid)), **memory_kib(pid)}
            for name, pid in procs.items()}
