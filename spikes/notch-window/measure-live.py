#!/usr/bin/env python3
"""Đo CPU và thời gian GPU render của gnome-shell và client notch trên phiên thật, không cần root.

CPU lấy từ utime+stime trong /proc/<pid>/stat. GPU lấy từ DRM fdinfo
(`drm-engine-render`, ns tích luỹ theo từng DRM client). Mỗi (pdev, client-id) chỉ tính một lần,
lấy giá trị lớn nhất vì nhiều fd dup cùng trỏ vào một client.

Dùng: measure-live.py [giây mỗi mẫu] [số mẫu]   (mặc định 10 3)
In một dòng JSON mỗi mẫu, rồi một dòng tổng hợp.
"""
import json
import os
import subprocess
import sys
import time

CLK_TCK = os.sysconf("SC_CLK_TCK")
CLIENT_PATTERN = r"^python3 .*client\.py --notch"


def pids_of(args: list[str]) -> list[int]:
    out = subprocess.run(["pgrep", "-u", str(os.getuid()), *args], capture_output=True, text=True)
    return [int(p) for p in out.stdout.split()]


def cpu_ticks(pid: int) -> int:
    with open(f"/proc/{pid}/stat") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def render_ns(pid: int) -> dict[str, int]:
    """Trả {pdev: ns render} cộng qua các DRM client riêng biệt của tiến trình."""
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


def snapshot(pid: int) -> tuple[int, dict[str, int]]:
    return cpu_ticks(pid), render_ns(pid)


def sample(procs: dict[str, int], seconds: float) -> dict:
    before = {name: snapshot(pid) for name, pid in procs.items()}
    t0 = time.monotonic()
    time.sleep(seconds)
    elapsed = time.monotonic() - t0
    after = {name: snapshot(pid) for name, pid in procs.items()}
    result = {}
    for name in procs:
        (c0, g0), (c1, g1) = before[name], after[name]
        gpu = {pdev: round(100 * (g1.get(pdev, 0) - g0.get(pdev, 0)) / 1e9 / elapsed, 2)
               for pdev in set(g0) | set(g1)}
        result[name] = {"cpu_pct": round(100 * (c1 - c0) / CLK_TCK / elapsed, 2), "gpu_render_pct": gpu}
    return result


def main(argv: list[str]) -> int:
    seconds = float(argv[1]) if len(argv) > 1 else 10.0
    count = int(argv[2]) if len(argv) > 2 else 3
    shell = pids_of(["-x", "gnome-shell"])
    if not shell:
        print("error: gnome-shell is not running for this user", file=sys.stderr)
        return 1
    procs = {"gnome-shell": shell[0]}
    client = pids_of(["-f", CLIENT_PATTERN])
    if client:
        procs["client"] = client[0]
    samples = []
    for _ in range(count):
        s = sample(procs, seconds)
        samples.append(s)
        print(json.dumps(s), flush=True)
    summary = {}
    for name in procs:
        cpus = [s[name]["cpu_pct"] for s in samples]
        gpus = [sum(s[name]["gpu_render_pct"].values()) for s in samples]
        summary[name] = {"cpu_pct_mean": round(sum(cpus) / len(cpus), 2),
                         "gpu_render_pct_mean": round(sum(gpus) / len(gpus), 2)}
    print(json.dumps({"summary": summary, "seconds": seconds, "count": count}))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
