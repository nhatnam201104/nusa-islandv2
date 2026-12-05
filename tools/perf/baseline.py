#!/usr/bin/env python3
"""Bộ đo T7 trên phiên thật: chạy các phép đo, đối chiếu ngưỡng trong docs/decisions.md, ghi report.json.

Dùng (từ gốc repo, notch đã cài bằng `make install` và đang chạy):
  tools/perf/baseline.py all              idle + frames + rss (~10 phút)
  tools/perf/baseline.py idle  [--seconds 60]
  tools/perf/baseline.py frames [--cycles 20]
  tools/perf/baseline.py rss   [--cycles 100]

Trong lúc đo: không dùng máy. Notch sẽ mở/đóng liên tục trên màn hình chính, `idle` tắt/bật extension
(đồng hồ nhảy qua lại), `frames` bật/tắt kính. Mọi thứ được trả về như cũ khi xong hoặc khi lỗi.
Kết quả: out/perf/<thời điểm>/report.json (+ file .syscap của sysprof). Mã thoát 1 nếu có ngưỡng hỏng.
"""
import argparse
import json
import signal
import sys
import time
from pathlib import Path

import scenarios
from session import SessionError, client_pid

REPO = Path(__file__).resolve().parents[2]
KIB_PER_MIB = 1024

# Ngưỡng: docs/decisions.md, mục "Ngân sách hiệu năng".
MAX_SHELL_IDLE_DELTA_PCT = 0.3
MAX_CLIENT_IDLE_WAKEUPS = 1.0
MAX_CLIENT_IDLE_CPU_PCT = 0.5
MAX_SHELL_RSS_GROWTH_MIB = 15
# docs/milestone-1-plan.md, T6: kính khi mở/đóng tốn thêm không quá 1 điểm CPU shell.
MAX_GLASS_DELTA_PCT = 1.0
# Tắt máy/đăng xuất gửi SIGTERM, đóng terminal gửi SIGHUP. Mặc định Python chết ngay, bỏ qua các khối
# finally, nên extension có thể bị để ở trạng thái tắt (đã xảy ra 2026-12-05).
CLEANUP_SIGNALS = (signal.SIGTERM, signal.SIGHUP)


def exit_on_signals() -> None:
    """Đổi SIGTERM/SIGHUP thành SystemExit để các khối finally trả extension và kính về như cũ."""
    def _raise(signum: int, _frame) -> None:
        raise SystemExit(128 + signum)
    for sig in CLEANUP_SIGNALS:
        signal.signal(sig, _raise)


def _check(name: str, value: float, limit: float, unit: str = "") -> dict:
    return {"check": name, "value": value, "limit": limit, "unit": unit, "ok": value <= limit}


def checks(report: dict) -> list[dict]:
    out = []
    if idle := report.get("idle"):
        out += [_check("shell CPU idle delta", idle["shell_cpu_delta_pct"], MAX_SHELL_IDLE_DELTA_PCT, "pt"),
                _check("client CPU idle", idle["client_cpu_pct_max"], MAX_CLIENT_IDLE_CPU_PCT, "%"),
                _check("client wakeups idle", idle["client_wakeups_per_s_max"], MAX_CLIENT_IDLE_WAKEUPS, "/s")]
    if frames := report.get("frames"):
        period = 1000 / frames["refresh_hz"]
        out += [_check("dropped frames", frames["dropped_total"], 0),
                _check("animations without frames", frames["windows_without_frames"], 0),
                _check("dispatch p99", frames["dispatch_p99_ms_max"], round(period, 3), "ms"),
                _check("glass shell CPU delta", frames["shell_cpu_glass_delta_pct"], MAX_GLASS_DELTA_PCT, "pt")]
    if rss := report.get("rss"):
        out.append(_check("shell RSS growth", round(rss["shell_rss_growth_kib"] / KIB_PER_MIB, 2),
                          MAX_SHELL_RSS_GROWTH_MIB, "MiB"))
    return out


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("all", "idle", "frames", "rss"))
    parser.add_argument("--seconds", type=float, default=60.0, help="seconds per idle block (default 60)")
    parser.add_argument("--cycles", type=int, default=None, help="open/close cycles (frames 20, rss 100)")
    parser.add_argument("--out", type=Path, default=None, help="output directory")
    args = parser.parse_args(argv)
    if args.cycles is not None and args.cycles < 1:
        parser.error("--cycles must be at least 1")
    if args.seconds <= 0:
        parser.error("--seconds must be positive")
    if client_pid() is None:
        print("error: notch process is not running (make install, then log in again)", file=sys.stderr)
        return 2

    exit_on_signals()
    out_dir = args.out or REPO / "out" / "perf" / time.strftime("%Y%m%d-%H%M%S")
    out_dir.mkdir(parents=True, exist_ok=True)
    report: dict = {"started": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
    try:
        if args.what in ("all", "idle"):
            report["idle"] = scenarios.idle_ab(args.seconds)
        if args.what in ("all", "frames"):
            report["frames"] = scenarios.frames_ab(out_dir, args.cycles or 20)
        if args.what in ("all", "rss"):
            cycles = args.cycles or 100
            report["rss"] = scenarios.rss_growth(cycles, every=max(1, cycles // 10))
    except SessionError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2
    finally:
        report["checks"] = checks(report)
        (out_dir / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))

    for c in report["checks"]:
        print(f"{'PASS' if c['ok'] else 'FAIL'}  {c['check']}: {c['value']}{c['unit']} (limit {c['limit']}{c['unit']})")
    print(f"report: {out_dir / 'report.json'}")
    return 0 if all(c["ok"] for c in report["checks"]) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
