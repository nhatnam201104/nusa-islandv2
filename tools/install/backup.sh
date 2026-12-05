#!/usr/bin/env bash
# Sao lưu cài đặt (dconf) và dữ liệu người dùng ra một file tar.gz.
# Dùng: tools/install/backup.sh <file.tar.gz>
set -euo pipefail
source "$(dirname "$0")/common.sh"

readonly OUT="$(realpath -m "${1:?output file}")"
[[ ! -e "$OUT" ]] || die "$OUT already exists"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
printf 'nusa-island-backup 1\nuuid %s\ncreated %s\n' "$UUID" "$(date -u +%FT%TZ)" >"$work/manifest.txt"
dconf dump "$DCONF_PATH" >"$work/settings.ini"
members=(manifest.txt settings.ini)
if [[ -d "$DATA_DIR" ]]; then
    cp -a "$DATA_DIR" "$work/data"
    members+=(data)
fi
mkdir -p "$(dirname "$OUT")"
tar -czf "$OUT" -C "$work" "${members[@]}"
chmod 600 "$OUT"
log "backup written to $OUT"
