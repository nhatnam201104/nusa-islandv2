#!/usr/bin/env bash
# Cài bản copy (không symlink) của extension + binary release vào thư mục người dùng và bật extension.
# Dùng: tools/install/install.sh <repo-root>   (make install gọi sẵn, đã build trước)
set -euo pipefail
source "$(dirname "$0")/common.sh"

readonly ROOT="$(realpath "${1:?repo root}")"
readonly BUILT_BIN="$ROOT/target/release/nusa-island"
[[ -x "$BUILT_BIN" ]] || die "missing $BUILT_BIN, run make build"

# Spike chiếm cùng chỗ giữa top bar và dời cùng đồng hồ: không cài chồng lên nhau.
if uuid_in_list enabled-extensions "$SPIKE_UUID"; then
    die "spike $SPIKE_UUID is enabled; remove it first: spikes/notch-window/uninstall-live.sh"
fi

# Binary: chép sang file tạm rồi đổi tên, nên cài đè được cả khi tiến trình cũ đang chạy (không ETXTBSY).
mkdir -p "$BIN_DIR"
install -m 755 "$BUILT_BIN" "$BIN.new"
mv -f "$BIN.new" "$BIN"

# Extension: dựng ở thư mục tạm cạnh đích rồi thay một lần, không để lại bản nửa cũ nửa mới.
mkdir -p "$(dirname "$EXT_DIR")"
staging="$(mktemp -d "$(dirname "$EXT_DIR")/.nusa-install.XXXXXX")"
trap 'rm -rf "$staging"' EXIT
for f in "${EXTENSION_FILES[@]}"; do
    install -D -m 644 "$ROOT/extension/$f" "$staging/$f"
done
mkdir -p "$staging/schemas"
install -m 644 "$ROOT/extension/schemas/$SCHEMA_ID.gschema.xml" "$staging/schemas/"
glib-compile-schemas --strict "$staging/schemas"
chmod 755 "$staging"
rm -rf "$EXT_DIR"
mv "$staging" "$EXT_DIR"
trap - EXIT

edit_uuid_list disabled-extensions remove "$UUID"
edit_uuid_list enabled-extensions add "$UUID"
if [[ "$(gsettings get org.gnome.shell disable-user-extensions)" == "true" ]]; then
    log "warning: disable-user-extensions is true, user extensions will not load"
fi

log "installed $EXT_DIR and $BIN"
log "log out and back in to load the extension (Wayland cannot reload extensions in place)"
