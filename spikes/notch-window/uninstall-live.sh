#!/usr/bin/env bash
# Gỡ spike notch-window khỏi phiên GNOME thật: tắt extension, bỏ UUID khỏi enabled-extensions, xoá symlink.
set -euo pipefail

readonly UUID="nusa-island-spike@nhatnam201104.github.io"
readonly TARGET="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$UUID"
readonly STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/nusa-island-spike"

gnome-extensions disable "$UUID" 2>/dev/null || true

current="$(gsettings get org.gnome.shell enabled-extensions)"
if [[ "$current" == *"'$UUID'"* ]]; then
    updated="$(python3 -I -c '
import ast, sys
items = ast.literal_eval(sys.argv[1].removeprefix("@as ")) or []
print(repr([i for i in items if i != sys.argv[2]]))
' "$current" "$UUID")"
    gsettings set org.gnome.shell enabled-extensions "$updated"
    echo "removed from enabled-extensions"
fi

if [[ -L "$TARGET" ]]; then
    rm "$TARGET"
    echo "removed $TARGET"
elif [[ -e "$TARGET" ]]; then
    echo "warning: $TARGET is not a symlink, left untouched" >&2
fi

rm -rf "$STATE_DIR"
echo "done"
