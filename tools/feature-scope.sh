#!/usr/bin/env bash
# Kiểm nhánh feature chỉ sửa file trong phạm vi của mình (nền chung T10).
#
# Dùng:
#   tools/feature-scope.sh <feature> [base]     so `git diff --name-only base...HEAD` (mặc định base=main)
#   tools/feature-scope.sh <feature> --stdin    đọc danh sách đường dẫn từng dòng từ stdin (để unit test)
#
# Mã thoát: 0 = hợp lệ (có thể có warning file chung), 1 = sửa ngoài phạm vi, 2 = tham số sai.
set -euo pipefail

readonly HERE="$(cd "$(dirname "$0")" && pwd)"
readonly TABLE="$HERE/feature-scope.txt"

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "usage: $0 <feature> [base|--stdin]" >&2
    exit 2
fi

readonly FEATURE="$1"
readonly MODE="${2:-main}"

exec python3 -c '
import re
import subprocess
import sys
from pathlib import Path

table_path, feature, mode = sys.argv[1:4]


def load_rules(path: str) -> tuple[dict[str, list[str]], list[str]]:
    features: dict[str, list[str]] = {}
    shared: list[str] = []
    for raw in Path(path).read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            raise ValueError(f"malformed scope rule: {raw!r}")
        owner, pattern = parts
        if owner == "shared":
            shared.append(pattern)
        else:
            features.setdefault(owner, []).append(pattern)
    return features, shared


def glob_to_regex(pattern: str) -> re.Pattern[str]:
    out = ["^"]
    i = 0
    n = len(pattern)
    while i < n:
        if pattern[i : i + 3] == "**/":
            out.append("(?:.*/)?")
            i += 3
        elif pattern[i : i + 2] == "**":
            out.append(".*")
            i += 2
        elif pattern[i] == "*":
            out.append("[^/]*")
            i += 1
        elif pattern[i] == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(pattern[i]))
            i += 1
    out.append("$")
    return re.compile("".join(out))


features, shared = load_rules(table_path)
if feature not in features:
    valid = ", ".join(sorted(features))
    print(f"error: unknown feature '\''{feature}'\'' (expected one of: {valid})", file=sys.stderr)
    sys.exit(2)

own_res = [glob_to_regex(p) for p in features[feature]]
shared_res = [glob_to_regex(p) for p in shared]

if mode == "--stdin":
    files = [line.strip() for line in sys.stdin if line.strip()]
else:
    proc = subprocess.run(
        ["git", "diff", "--name-only", f"{mode}...HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        print(f"error: git diff failed: {proc.stderr.strip()}", file=sys.stderr)
        sys.exit(2)
    files = [line.strip() for line in proc.stdout.splitlines() if line.strip()]

errors = 0
for path in files:
    if any(r.match(path) for r in own_res):
        continue
    if any(r.match(path) for r in shared_res):
        print(f"warning: shared file modified by '\''{feature}'\'': {path}", file=sys.stderr)
        continue
    print(f"error: '\''{feature}'\'' must not modify: {path}", file=sys.stderr)
    errors += 1

sys.exit(1 if errors else 0)
' "$TABLE" "$FEATURE" "$MODE"
