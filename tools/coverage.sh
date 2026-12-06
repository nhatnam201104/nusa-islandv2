#!/usr/bin/env bash
# Coverage gộp: unit test + chạy tiến trình GTK thật trên Broadway (tools/snapshot-broadway.sh).
# Phần GTK chỉ chạy được khi có cửa sổ, nên `cargo llvm-cov` thường báo 0% cho app.rs và notch/.
# Dùng: tools/coverage.sh [--html]
set -euo pipefail

readonly ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# shellcheck disable=SC1090
source <(cargo llvm-cov show-env --sh 2>/dev/null)
cargo llvm-cov clean --workspace
cargo test -q -p nusa-island
NUSA_SCENARIO=core "$ROOT/tools/snapshot-broadway.sh" "$ROOT/out/snapshots-cov-core" >/dev/null
NUSA_BROADWAY_DISPLAY=:19 NUSA_SCENARIO=views "$ROOT/tools/snapshot-broadway.sh" "$ROOT/out/snapshots-cov" >/dev/null
if [[ "${1:-}" == "--html" ]]; then
    cargo llvm-cov report -p nusa-island --html
    echo "report: $ROOT/target/llvm-cov/html/index.html"
else
    cargo llvm-cov report -p nusa-island --summary-only
fi
