#!/usr/bin/env bash
# Gỡ hẳn: tắt trong shell đang chạy (trả đồng hồ, kill tiến trình), bỏ UUID khỏi danh sách,
# xoá extension, binary, dữ liệu và cài đặt dconf. Muốn giữ cài đặt thì `make backup` trước.
set -euo pipefail
source "$(dirname "$0")/common.sh"

disable_live "$UUID"
edit_uuid_list enabled-extensions remove "$UUID"
edit_uuid_list disabled-extensions remove "$UUID"

rm -rf "$EXT_DIR" "$BIN_DIR" "$DATA_DIR" "$CACHE_DIR"
dconf reset -f "$DCONF_PATH"
log "removed extension, binary, data and settings"
