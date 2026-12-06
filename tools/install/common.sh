# Dùng chung cho install/uninstall/backup/restore. `source` từ các script cùng thư mục.
# Mọi đường dẫn theo XDG, nên test được trong sandbox bằng cách đổi HOME / XDG_* (tests/install/run.sh).

readonly UUID="nusa-island@nhatnam201104.github.io"
readonly SPIKE_UUID="nusa-island-spike@nhatnam201104.github.io"
readonly SCHEMA_ID="org.gnome.shell.extensions.nusa-island"
readonly DCONF_PATH="/org/gnome/shell/extensions/nusa-island/"
readonly EXT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$UUID"
# P3: binary riêng, không lẫn với lệnh người dùng trong ~/.local/bin. Khớp DEFAULT_CLIENT_PATH ở extension.js.
readonly BIN_DIR="$HOME/.local/libexec/nusa-island"
readonly BIN="$BIN_DIR/nusa-island"
# Dữ liệu và cache của các mốc sau (clipboard, ảnh bìa media…). Backup giữ DATA_DIR, uninstall xoá cả hai.
readonly DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/nusa-island"
readonly CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/nusa-island"
readonly EXTENSION_FILES=(
    metadata.json extension.js session.js clientProcess.js notchLayer.js glass.js
    visibility.js revealPolicy.js revealController.js edgeBarrier.js panelClock.js panelDock.js
    panelSync.js featureRouter.js
    features/index.js features/media.js features/system.js features/clipboard.js
    features/lockscreen.js features/calendar.js features/tray.js features/notifications.js
)

log() { printf 'nusa-island: %s\n' "$*"; }
die() { printf 'nusa-island: error: %s\n' "$*" >&2; exit 1; }

# Danh sách gsettings kiểu `as` → thêm/bớt một phần tử, giữ nguyên thứ tự các phần tử khác.
# $1: key của org.gnome.shell, $2: add|remove, $3: uuid
edit_uuid_list() {
    local key="$1" op="$2" item="$3" current updated
    current="$(gsettings get org.gnome.shell "$key")"
    updated="$(python3 -I - "$current" "$op" "$item" <<'PY'
import ast, sys
raw, op, item = sys.argv[1:4]
items = ast.literal_eval(raw.removeprefix("@as ")) or []
if op == "add":
    items = items if item in items else [*items, item]
else:
    items = [i for i in items if i != item]
print(repr(items))
PY
)"
    [[ "$updated" == "$current" ]] || gsettings set org.gnome.shell "$key" "$updated"
}

uuid_in_list() {
    [[ "$(gsettings get org.gnome.shell "$1")" == *"'$2'"* ]]
}

# Tắt extension trong shell đang chạy (trả đồng hồ, kill tiến trình). Không có shell (sandbox) thì bỏ qua.
disable_live() {
    gnome-extensions disable "$1" >/dev/null 2>&1 || true
}
