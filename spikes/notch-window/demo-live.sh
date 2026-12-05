#!/usr/bin/env bash
# Điều khiển notch đang chạy trên phiên thật (sau install-live.sh), không cần đăng xuất.
# Ghi lệnh thẳng vào stdin của client: /proc/<pid>/fd/0 là pipe do gnome-shell giữ, mở nó để ghi
# sẽ ghi vào cùng pipe đó.
#
# Dùng: ./demo-live.sh <màn>          mở màn: home music music-output music-lyrics music-lyrics-full
#                                      calendar tray prompter prompter-voice ai files
#       ./demo-live.sh cycle [giây]   lần lượt qua mọi màn (mặc định 3 s mỗi màn), rồi thu gọn
#       ./demo-live.sh off            thu gọn
#       ./demo-live.sh reload         bật lại client để nạp code client.py / nook/ mới
set -euo pipefail

readonly VIEWS=(home music music-output music-lyrics music-lyrics-full calendar tray prompter prompter-voice ai files)

client_pid() {
    local pid
    pid="$(pgrep -u "$(id -u)" -f '^python3 .*client\.py --notch' | head -1 || true)"
    if [[ -z "$pid" ]]; then
        echo "error: notch client is not running (is the spike extension enabled?)" >&2
        exit 1
    fi
    if [[ "$(readlink "/proc/$pid/fd/0")" != pipe:* ]]; then
        echo "error: stdin of pid $pid is not a pipe" >&2
        exit 1
    fi
    echo "$pid"
}

send() {
    local pid
    pid="$(client_pid)"
    printf '%s\n' "$@" >"/proc/$pid/fd/0"
}

is_view() {
    local needle="$1" item
    for item in "${VIEWS[@]}"; do [[ "$item" == "$needle" ]] && return 0; done
    return 1
}

reload() {
    local old new waited=0
    old="$(client_pid)"
    kill "$old"
    while (( waited < 50 )); do
        sleep 0.1
        waited=$((waited + 1))
        new="$(pgrep -u "$(id -u)" -f '^python3 .*client\.py --notch' | head -1 || true)"
        if [[ -n "$new" && "$new" != "$old" ]]; then
            echo "client reloaded: $old -> $new"
            return 0
        fi
    done
    echo "error: client did not respawn within 5 s" >&2
    exit 1
}

case "${1:-}" in
    cycle)
        delay="${2:-3}"
        [[ "$delay" =~ ^[0-9]+$ ]] || { echo "error: delay must be whole seconds" >&2; exit 2; }
        for view in "${VIEWS[@]}"; do send "tab $view"; echo "$view"; sleep "$delay"; done
        send collapse
        echo "off"
        ;;
    off) send collapse; echo "off" ;;
    reload) reload ;;
    "") sed -n '5,10p' "$0"; exit 2 ;;
    *)
        if ! is_view "$1"; then
            echo "error: unknown view '$1' (${VIEWS[*]})" >&2
            exit 2
        fi
        send "tab $1"
        echo "$1"
        ;;
esac
