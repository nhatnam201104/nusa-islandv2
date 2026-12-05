#!/usr/bin/env bash
# Kịch bản headless Mốc 1 / T4: chạy extension sản phẩm + harness trong một gnome-shell headless tách biệt.
# Mọi thư mục XDG (gồm XDG_RUNTIME_DIR, xem spikes/notch-window/run-headless.sh) nằm trong sandbox tạm,
# không đụng phiên GNOME thật.
#
# Dùng: tests/headless/run.sh [thư-mục-kết-quả]        (mặc định out/headless)
#       NUSA_TEST_CYCLES=5 tests/headless/run.sh       (số vòng tắt/bật, mặc định 20)
#       NUSA_USER_GTK=1 tests/headless/run.sh          (dùng theme GTK4 của người dùng, chỉ đọc)
#       NUSA_EXTRA_UUIDS="a@x b@y" NUSA_DCONF_FILE=f.ini tests/headless/run.sh
#           (bật thêm extension đã cài của người dùng, nạp cài đặt dconf của chúng)
# Thoát 0 khi report.passed và log không có CRITICAL / JS ERROR.
set -euo pipefail

readonly HERE="$(cd "$(dirname "$0")" && pwd)"
readonly ROOT="$(cd "$HERE/../.." && pwd)"
readonly PRODUCT_UUID="nusa-island@nhatnam201104.github.io"
readonly HARNESS_UUID="nusa-island-test@nhatnam201104.github.io"
readonly SCHEMA_ID="org.gnome.shell.extensions.nusa-island"
readonly OUT="$(realpath -m "${1:-$ROOT/out/headless}")"
readonly REFRESH="${NUSA_REFRESH:-60}"
readonly TIMEOUT_S="${NUSA_TIMEOUT:-480}"
readonly WAYLAND_NAME="nusa-test-$$"
readonly EXTRA_UUIDS="${NUSA_EXTRA_UUIDS:-}"
readonly DCONF_FILE="${NUSA_DCONF_FILE:-}"
readonly DEMO_FLAG="${NUSA_DEMO:-1}"
readonly USER_EXT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions"
readonly CLIENT="$ROOT/target/debug/nusa-island"

cargo build --quiet --manifest-path "$ROOT/Cargo.toml" -p nusa-island
glib-compile-schemas --strict "$ROOT/extension/schemas"

SANDBOX="$(mktemp -d /tmp/nusa-test.XXXXXX)"
readonly SANDBOX
cleanup() {
    fusermount3 -u -z "$SANDBOX/runtime/doc" 2>/dev/null || true
    rm -rf "$SANDBOX" || echo "warning: could not fully remove $SANDBOX" >&2
}
trap cleanup EXIT

mkdir -p "$SANDBOX"/{config,cache,state,runtime,data/gnome-shell/extensions} "$OUT"
chmod 700 "$SANDBOX/runtime"
rm -f "$OUT"/*.png "$OUT"/report.json "$OUT"/shell.log
ln -s "$ROOT/extension" "$SANDBOX/data/gnome-shell/extensions/$PRODUCT_UUID"
ln -s "$HERE/harness" "$SANDBOX/data/gnome-shell/extensions/$HARNESS_UUID"
for extra in $EXTRA_UUIDS; do
    if [[ ! -d "$USER_EXT_DIR/$extra" ]]; then
        echo "error: extension $extra not installed in $USER_EXT_DIR" >&2
        exit 1
    fi
    ln -s "$USER_EXT_DIR/$extra" "$SANDBOX/data/gnome-shell/extensions/$extra"
done
if [[ -n "${NUSA_USER_GTK:-}" ]]; then
    readonly USER_GTK_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/gtk-4.0"
    if [[ ! -d "$USER_GTK_DIR" ]]; then
        echo "error: NUSA_USER_GTK set but $USER_GTK_DIR does not exist" >&2
        exit 1
    fi
    ln -s "$USER_GTK_DIR" "$SANDBOX/config/gtk-4.0"
fi
if [[ -n "$DCONF_FILE" && ! -f "$DCONF_FILE" ]]; then
    echo "error: NUSA_DCONF_FILE=$DCONF_FILE not found" >&2
    exit 1
fi

# Chạy bên trong session bus riêng (dbus-run-session).
inner() {
    # Harness phải bật trước extension sản phẩm: tắt một extension thì gnome-shell tạm tắt rồi bật lại
    # mọi extension bật sau nó (_callExtensionDisable), sẽ huỷ harness giữa kịch bản tắt/bật.
    local uuids="'$PRODUCT_UUID'"
    for extra in $EXTRA_UUIDS; do uuids="'$extra', $uuids"; done
    uuids="'$HARNESS_UUID', $uuids"
    gsettings set org.gnome.shell enabled-extensions "[$uuids]"
    gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'
    GSETTINGS_SCHEMA_DIR="$ROOT/extension/schemas" gsettings set "$SCHEMA_ID" client-path "$CLIENT"
    if [[ -n "$DCONF_FILE" ]]; then dconf load / <"$DCONF_FILE"; fi

    gnome-shell --headless --no-x11 \
        --virtual-monitor "1920x1080@${REFRESH}" \
        --wayland-display "$WAYLAND_NAME" >"$OUT/shell.log" 2>&1 &
    local shell_pid=$!

    local waited=0
    while [[ ! -f "$OUT/report.json" ]] && kill -0 "$shell_pid" 2>/dev/null; do
        sleep 1
        waited=$((waited + 1))
        if (( waited >= TIMEOUT_S )); then
            echo "timeout after ${TIMEOUT_S}s" >&2
            break
        fi
    done
    kill "$shell_pid" 2>/dev/null || true
    wait "$shell_pid" 2>/dev/null || true
}

export -f inner
export PRODUCT_UUID HARNESS_UUID SCHEMA_ID ROOT OUT REFRESH TIMEOUT_S WAYLAND_NAME EXTRA_UUIDS DCONF_FILE CLIENT

DEMO_ENV=()
if [[ "$DEMO_FLAG" == "1" ]]; then
    DEMO_ENV=(NUSA_DEMO=1)
else
    DEMO_ENV=(-u NUSA_DEMO)
fi

env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
    "${DEMO_ENV[@]}" \
    XDG_CONFIG_HOME="$SANDBOX/config" \
    XDG_CACHE_HOME="$SANDBOX/cache" \
    XDG_STATE_HOME="$SANDBOX/state" \
    XDG_DATA_HOME="$SANDBOX/data" \
    XDG_RUNTIME_DIR="$SANDBOX/runtime" \
    NUSA_TEST_OUT="$OUT" ${NUSA_WAYLAND_DEBUG:+WAYLAND_DEBUG=client} \
    NUSA_TEST_CLIENT_PATH="$CLIENT" \
    dbus-run-session -- bash -c inner

# Tiến trình notch sót lại sau khi shell chết là lỗi dọn dẹp.
if pgrep -fx "$CLIENT" >/dev/null; then
    echo "FAIL: nusa-island process outlived the shell" >&2
    pkill -fx "$CLIENT" || true
    exit 1
fi
if [[ ! -f "$OUT/report.json" ]]; then
    echo "FAIL: no report; see $OUT/shell.log" >&2
    exit 1
fi

# Bỏ phần log sau khi shell bắt đầu tắt: gnome-shell có lỗi dispose riêng lúc tắt (vd. PowerToggle),
# không liên quan tới kịch bản.
readonly BAD_LOG="$(sed '/Shutting down GNOME Shell/q' "$OUT/shell.log" | grep -E 'CRITICAL|JS ERROR|JS WARNING' || true)"
readonly PASSED="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["passed"])' "$OUT/report.json")"
python3 - "$OUT/report.json" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
for name, ok in r["checks"].items():
    print(f"  {'ok  ' if ok else 'FAIL'} {name}")
t = r["timings"]
c = t.get("cycles") or {}
print(f"  respawn {t.get('respawnMs')} ms; {c.get('count')} cycles, "
      f"enable->pinned {c.get('enableMs')} ms, disable->clean {c.get('disableMs')} ms")
PY
echo "report: $OUT/report.json"
if [[ -n "$BAD_LOG" ]]; then
    echo "FAIL: shell.log has warnings:" >&2
    echo "$BAD_LOG" >&2
    exit 1
fi
if [[ "$DEMO_FLAG" != "1" ]] && ! grep -q 'no feature demo for message, dropped' "$OUT/shell.log"; then
    echo "FAIL: expected log entry for dropped demo.* message without NUSA_DEMO" >&2
    exit 1
fi
[[ "$PASSED" == "True" ]] || { echo "FAIL: scenario checks failed" >&2; exit 1; }
echo "PASS"
