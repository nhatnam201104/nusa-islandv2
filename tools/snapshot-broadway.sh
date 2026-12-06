#!/usr/bin/env bash
# Chạy tiến trình notch trên backend Broadway (không hiện gì lên màn hình thật), đẩy một kịch bản
# tin JSON vào stdin và chụp cửa sổ mỗi lần animation dừng (NUSA_SNAPSHOT_DIR).
# Theme GTK của người dùng (~/.config/gtk-4.0) vẫn được nạp: kiểm luôn bẫy nền theme.
#
# Dùng: tools/snapshot-broadway.sh [thư-mục-kết-quả]   (mặc định out/snapshots)
#   NUSA_SCENARIO=demo: kịch bản nội dung (nền chung T5) với feature demo (NUSA_DEMO=1, bản debug):
#   activity ở dạng thu gọn, cross-fade giữa các màn, viên nang ghép thanh, rồi mở và đứng yên 8 s.
#   NUSA_SNAPSHOT_FRAMES=1: chụp cả từng khung đang chuyển động (`NNN-frame-<mode>.png`).
set -euo pipefail

readonly ROOT="$(cd "$(dirname "$0")/.." && pwd)"
readonly OUT="$(realpath -m "${1:-$ROOT/out/snapshots}")"
readonly DISPLAY_NUM="${NUSA_BROADWAY_DISPLAY:-:9}"
readonly SCENARIO="${NUSA_SCENARIO:-core}"

cargo build -q --manifest-path "$ROOT/Cargo.toml" -p nusa-island
mkdir -p "$OUT"
rm -f "$OUT"/*.png "$OUT"/stdout.jsonl "$OUT"/stderr.log

readonly PORT=$((8080 + ${DISPLAY_NUM#:}))
readonly CHROME_PROFILE="$(mktemp -d /tmp/nusa-broadway-chrome.XXXXXX)"
gtk4-broadwayd --port "$PORT" "$DISPLAY_NUM" >/dev/null 2>&1 &
readonly BROADWAY_PID=$!
cleanup() {
    kill "$BROADWAY_PID" "${CHROME_PID:-}" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$CHROME_PROFILE"
}
trap cleanup EXIT
sleep 0.5
# Broadway chỉ chạy frame clock khi có client trình duyệt xác nhận khung hình.
google-chrome --headless=new --disable-gpu --no-first-run --user-data-dir="$CHROME_PROFILE" \
    "http://127.0.0.1:$PORT/" >/dev/null 2>&1 &
CHROME_PID=$!
sleep 2

send() { printf '%s\n' "$1"; sleep "${2:-0.8}"; }
core_scenario() {
    send '{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":1.0}}' 0.5
    send '{"t":"reveal","on":true,"reason":"edge"}'
    send '{"t":"open","reason":"click"}'
    send '{"t":"close","reason":"click"}'
    send '{"t":"dock","w":300,"h":32}'
    send '{"t":"dock"}'
    send '{"t":"reveal","on":false,"reason":"edge"}'
    send '{"t":"visible","on":false}' 0.2
    send '{"t":"open","reason":"key"}' 0.5
}
demo_scenario() {
    send '{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":1.0}}' 0.5
    send '{"t":"demo.activity","on":true}' 0.3
    send '{"t":"reveal","on":true,"reason":"activity"}'
    send '{"t":"demo.show","view":"demo"}' 0.3
    send '{"t":"open","reason":"click"}'
    send '{"t":"demo.show","view":"home"}'
    send '{"t":"demo.show","view":"demo"}'
    send '{"t":"close","reason":"click"}'
    send '{"t":"dock","w":300,"h":32}'
    send '{"t":"dock"}'
    send '{"t":"demo.activity","on":false}'
    send '{"t":"demo.activity","on":true,"ms":600}' 1.2
    send '{"t":"demo.show","view":"demo"}' 0.1
    send '{"t":"open","reason":"click"}' 1
    echo "--- rest $(date +%s.%N)" >&2
    sleep 8
}
home_scenario() {
    send '{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":1.0}}' 0.5
    send '{"t":"demo.fill","slot":"media"}' 0.05
    send '{"t":"demo.fill","slot":"timer"}' 0.05
    send '{"t":"demo.fill","slot":"mixer"}' 0.05
    send '{"t":"demo.fill","slot":"meters"}' 0.05
    send '{"t":"demo.fill","slot":"week"}' 0.05
    send '{"t":"open","reason":"click"}' 0.8
    send '{"t":"demo.fill","slot":"timer","on":false}' 0.05
    send '{"t":"demo.fill","slot":"mixer","on":false}' 0.05
    send '{"t":"demo.fill","slot":"meters","on":false}' 0.05
    send '{"t":"demo.fill","slot":"week","on":false}' 0.05
    send '{"t":"demo.show","view":"demo"}' 0.8
    send '{"t":"demo.show","view":"home"}' 0.8
}
views_scenario() {
    local sample="$OUT/broadway-sample.txt"
    printf 'broadway sample\n' > "$sample"
    local now_ts
    now_ts="$(date +%s)"
    send '{"t":"hello","proto":1,"monitor":{"w":1920,"h":1080,"scale":1.0}}' 0.5
    send '{"t":"home_slots","slots":["media","timer","mixer","meters","week"]}' 0.2
    send '{"t":"system.audio_state","master":{"id":1,"name":"Built-in Speakers","volume":0.6,"muted":false,"icon":"audio-speakers-symbolic"},"apps":[{"id":10,"name":"Firefox","volume":0.8,"muted":false,"icon":"firefox"}],"outputs":[{"id":7,"name":"Speakers","origin":"Built-in Audio","icon":"audio-speakers","active":true},{"id":14,"name":"Headphones","origin":"Bluetooth Audio","icon":"audio-headphones","active":false}]}' 0.2
    send '{"t":"clipboard.copied","text":"Nusa Island sample clipboard entry"}' 0.2
    send "{\"t\":\"calendar.add_event\",\"title\":\"Broadway Event\",\"start_ts\":$now_ts,\"end_ts\":$((now_ts + 3600)),\"all_day\":false}" 0.2
    send "{\"t\":\"tray.add_uris\",\"uris\":[\"file://$sample\"]}" 0.2
    send '{"t":"reveal","on":true,"reason":"edge"}'
    send '{"t":"open","reason":"click"}' 0.8
    send '{"t":"calendar.timer_cmd","action":"start"}' 0.4
    send '{"t":"calendar.timer_cmd","action":"pause"}' 0.2
    send '{"t":"demo.show","view":"music"}' 0.7
    send '{"t":"demo.show","view":"music-output"}' 0.8
    send '{"t":"demo.show","view":"calendar"}' 0.8
    send '{"t":"demo.show","view":"tray"}' 0.8
    send '{"t":"demo.show","view":"files"}' 0.8
    send '{"t":"demo.show","view":"home"}' 0.7
    send '{"t":"close","reason":"click"}'
    send '{"t":"system.osd","kind":"volume","level":0.7,"muted":false,"icon":"audio-volume-medium-symbolic","label":"Speakers"}' 0.6
    send '{"t":"dock","w":300,"h":32}'
    send '{"t":"dock"}'
    send '{"t":"tray.clear"}' 0.2
    send '{"t":"calendar.timer_cmd","action":"reset"}' 0.2
    send '{"t":"reveal","on":false,"reason":"edge"}'
    send '{"t":"visible","on":false}' 0.2
    send '{"t":"open","reason":"key"}' 0.5
}
case "$SCENARIO" in
    core) export -n NUSA_DEMO 2>/dev/null || true ;;
    demo|home|views) export NUSA_DEMO=1 ;;
    *) echo "unknown NUSA_SCENARIO=$SCENARIO (core|demo|home|views)" >&2; exit 2 ;;
esac
"${SCENARIO}_scenario" | GDK_BACKEND=broadway BROADWAY_DISPLAY="$DISPLAY_NUM" NUSA_SNAPSHOT_DIR="$OUT" \
    "$ROOT/target/debug/nusa-island" >"$OUT/stdout.jsonl" 2>"$OUT/stderr.log"

echo "exit: $?"
echo "--- stdout"; cat "$OUT/stdout.jsonl"
echo "--- stderr"; cat "$OUT/stderr.log"
