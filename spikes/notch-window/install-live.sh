#!/usr/bin/env bash
# Cài spike notch-window vào phiên GNOME thật để thử bằng tay.
# - Tạo symlink extension trong ~/.local/share/gnome-shell/extensions
# - Thêm UUID vào org.gnome.shell enabled-extensions (lưu bản cũ để gỡ lại)
# GNOME trên Wayland chỉ nhận extension mới sau khi đăng xuất / đăng nhập lại.
# Gỡ: ./uninstall-live.sh
set -euo pipefail

readonly HERE="$(cd "$(dirname "$0")" && pwd)"
readonly UUID="nusa-island-spike@nhatnam201104.github.io"
readonly EXT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions"
readonly TARGET="$EXT_DIR/$UUID"
readonly STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/nusa-island-spike"
readonly BACKUP="$STATE_DIR/enabled-extensions.before"

if [[ -e "$TARGET" && ! -L "$TARGET" ]]; then
    echo "error: $TARGET exists and is not a symlink; refusing to overwrite" >&2
    exit 1
fi

mkdir -p "$EXT_DIR" "$STATE_DIR"
ln -sfn "$HERE/extension" "$TARGET"

current="$(gsettings get org.gnome.shell enabled-extensions)"
[[ -f "$BACKUP" ]] || printf '%s\n' "$current" >"$BACKUP"

if [[ "$current" == *"'$UUID'"* ]]; then
    echo "already in enabled-extensions"
else
    updated="$(python3 -I -c '
import ast, sys
items = ast.literal_eval(sys.argv[1].removeprefix("@as ")) or []
print(repr(items + [sys.argv[2]]))
' "$current" "$UUID")"
    gsettings set org.gnome.shell enabled-extensions "$updated"
    echo "added to enabled-extensions"
fi

if [[ "$(gsettings get org.gnome.shell disable-user-extensions)" == "true" ]]; then
    echo "warning: disable-user-extensions is true, user extensions will not load" >&2
fi

cat <<EOF
installed: $TARGET -> $HERE/extension
backup of previous enabled-extensions: $BACKUP

Next: log out and log back in. Then follow the checklist in README.md.
Logs: journalctl -b /usr/bin/gnome-shell -g nusa-spike
EOF
