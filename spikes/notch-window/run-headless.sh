#!/usr/bin/env bash
# Chạy spike notch-window (S10 + S11) trong một gnome-shell headless tách biệt.
# Cấu hình, dconf, cache, runtime dir và thư mục extension đều nằm trong sandbox tạm,
# nên không đụng tới phiên GNOME thật của người dùng. Riêng XDG_RUNTIME_DIR phải tách:
# gnome-shell tạo $XDG_RUNTIME_DIR/gnome-shell-disable-extensions lúc khởi động và chỉ xoá
# sau ~60 s. Nếu dùng chung với phiên thật, file sót lại khiến systemd tắt mọi extension
# của phiên thật khi gnome-shell thật crash.
#
# Dùng: ./run-headless.sh [thư-mục-kết-quả]   (mặc định ./out)
#       NUSA_REFRESH=60 ./run-headless.sh      (đổi tần số màn hình ảo)
set -euo pipefail

readonly HERE="$(cd "$(dirname "$0")" && pwd)"
readonly UUID="nusa-island-spike@nhatnam201104.github.io"
readonly OUT="$(realpath -m "${1:-$HERE/out}")"
readonly REFRESH="${NUSA_REFRESH:-144}"
readonly TIMEOUT_S="${NUSA_TIMEOUT:-120}"
readonly WAYLAND_NAME="nusa-spike-$$"

SANDBOX="$(mktemp -d /tmp/nusa-spike.XXXXXX)"
readonly SANDBOX

# xdg-document-portal được bus riêng kích hoạt sẽ gắn FUSE tại runtime/doc. Phải gỡ trước khi xoá.
cleanup() {
    fusermount3 -u -z "$SANDBOX/runtime/doc" 2>/dev/null || true
    rm -rf "$SANDBOX" || echo "warning: could not fully remove $SANDBOX" >&2
}
trap cleanup EXIT

mkdir -p "$SANDBOX"/{config,cache,state,runtime,data/gnome-shell/extensions} "$OUT"
chmod 700 "$SANDBOX/runtime"
rm -f "$OUT"/*.png "$OUT"/report.json "$OUT"/shell.log
ln -s "$HERE/extension" "$SANDBOX/data/gnome-shell/extensions/$UUID"

# Phần chạy bên trong session bus riêng (dbus-run-session).
inner() {
    gsettings set org.gnome.shell enabled-extensions "['$UUID']"
    gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'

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
export UUID OUT REFRESH TIMEOUT_S WAYLAND_NAME

env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
    XDG_CONFIG_HOME="$SANDBOX/config" \
    XDG_CACHE_HOME="$SANDBOX/cache" \
    XDG_STATE_HOME="$SANDBOX/state" \
    XDG_DATA_HOME="$SANDBOX/data" \
    XDG_RUNTIME_DIR="$SANDBOX/runtime" \
    NUSA_SPIKE_OUT="$OUT" \
    dbus-run-session -- bash -c inner

if [[ -f "$OUT/report.json" ]]; then
    echo "report: $OUT/report.json"
else
    echo "no report; see $OUT/shell.log" >&2
    exit 1
fi
