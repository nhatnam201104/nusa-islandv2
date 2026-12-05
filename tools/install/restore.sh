#!/usr/bin/env bash
# Khôi phục từ file của backup.sh. Chỉ nhận đúng các mục backup.sh tạo ra; file lạ hoặc đường dẫn
# thoát ra ngoài (tuyệt đối, `..`, symlink) thì từ chối, không giải nén gì.
# Dùng: tools/install/restore.sh <file.tar.gz>
set -euo pipefail
source "$(dirname "$0")/common.sh"

readonly IN="$(realpath "${1:?backup file}")"
[[ -f "$IN" ]] || die "$IN not found"

python3 -I - "$IN" <<'PY' || die "refusing $IN: not a nusa-island backup"
import sys, tarfile
with tarfile.open(sys.argv[1], "r:gz") as tar:
    for m in tar.getmembers():
        name = m.name.removeprefix("./")
        parts = name.split("/")
        allowed = name in ("manifest.txt", "settings.ini") or parts[0] == "data"
        if not allowed or name.startswith("/") or ".." in parts or not (m.isfile() or m.isdir()):
            sys.exit(f"unexpected member {m.name!r}")
PY

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
tar -xzf "$IN" -C "$work" --no-same-owner --no-same-permissions
grep -qx 'nusa-island-backup 1' "$work/manifest.txt" || die "unknown backup format"

dconf reset -f "$DCONF_PATH"
dconf load "$DCONF_PATH" <"$work/settings.ini"
restored="settings"
if [[ -d "$work/data" ]]; then
    rm -rf "$DATA_DIR"
    mkdir -p "$(dirname "$DATA_DIR")"
    cp -a "$work/data" "$DATA_DIR"
    restored+=" and data"
fi
log "restored $restored from $IN"
