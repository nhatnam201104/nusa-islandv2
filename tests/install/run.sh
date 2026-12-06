#!/usr/bin/env bash
# Kiểm make install / backup / restore / uninstall trong sandbox: HOME, XDG_* và dconf đều tạm,
# không đụng phiên thật. Kèm một lần chạy gnome-shell headless với chính bản đã cài (không phải repo)
# để chắc chắn bản cài đủ file và nạp được.
# Dùng: tests/install/run.sh   (cần target/release/nusa-island: make build)
set -euo pipefail

readonly ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SANDBOX="$(mktemp -d /tmp/nusa-install-test.XXXXXX)"
readonly SANDBOX
cleanup() {
    fusermount3 -u -z "$SANDBOX/runtime/doc" 2>/dev/null || true
    rm -rf "$SANDBOX"
}
trap cleanup EXIT
mkdir -p "$SANDBOX"/{home,runtime}
chmod 700 "$SANDBOX/runtime"

inner() {
    set -euo pipefail
    local fails=0
    local uuid="nusa-island@nhatnam201104.github.io"
    local spike="nusa-island-spike@nhatnam201104.github.io"
    local ext_dir="$HOME/.local/share/gnome-shell/extensions/$uuid"
    local bin="$HOME/.local/libexec/nusa-island/nusa-island"
    local data_dir="$HOME/.local/share/nusa-island"
    local schema_id="org.gnome.shell.extensions.nusa-island"
    local backup="$HOME/backups/one.tar.gz"
    ok() { printf '  ok   %s\n' "$1"; }
    bad() { printf '  FAIL %s\n' "$1"; fails=$((fails + 1)); }
    expect() { local name="$1"; shift; if "$@"; then ok "$name"; else bad "$name"; fi; }
    our_key() { GSETTINGS_SCHEMA_DIR="$ext_dir/schemas" gsettings "$@"; }

    gsettings set org.gnome.shell enabled-extensions "['a@x', 'b@y']"
    gsettings set org.gnome.shell disabled-extensions "['$uuid', 'c@z']"
    local before
    before="$(gsettings get org.gnome.shell enabled-extensions)"

    "$ROOT/tools/install/install.sh" "$ROOT" >/dev/null
    expect "extension files installed" test -f "$ext_dir/metadata.json" -a -f "$ext_dir/session.js" -a -f "$ext_dir/schemas/gschemas.compiled"
    expect "extension is a copy, not a symlink" test ! -L "$ext_dir"
    expect "binary installed" test -x "$bin"
    expect "appended to enabled-extensions, order kept" test "$(gsettings get org.gnome.shell enabled-extensions)" = "['a@x', 'b@y', '$uuid']"
    expect "removed from disabled-extensions" test "$(gsettings get org.gnome.shell disabled-extensions)" = "['c@z']"
    local every_module=1
    while IFS= read -r jsfile; do
        local dir
        dir="$(dirname "$jsfile")"
        for rel in $(grep -hoE "from '\.\.?/[^']+\.js'" "$jsfile" | sed "s/from '//; s/'//" | sort -u); do
            [[ -f "$dir/$rel" ]] || { every_module=0; echo "    missing module $rel (from $jsfile)"; }
        done
    done < <(find "$ext_dir" -name '*.js' | sort)
    expect "every imported module is installed" test "$every_module" = 1

    "$ROOT/tools/install/install.sh" "$ROOT" >/dev/null
    expect "reinstall keeps a single entry" test "$(gsettings get org.gnome.shell enabled-extensions)" = "['a@x', 'b@y', '$uuid']"
    expect "reinstall leaves no staging dir" test -z "$(find "$HOME/.local/share/gnome-shell/extensions" -maxdepth 1 -name '.nusa-install.*')"

    gsettings set org.gnome.shell enabled-extensions "['a@x', 'b@y', '$uuid', '$spike']"
    if "$ROOT/tools/install/install.sh" "$ROOT" >/dev/null 2>&1; then bad "refuses while spike is enabled"; else ok "refuses while spike is enabled"; fi
    gsettings set org.gnome.shell enabled-extensions "['a@x', 'b@y', '$uuid']"

    # Bản đã cài nạp được trong gnome-shell thật (headless), dùng client-path mặc định.
    gnome-shell --headless --no-x11 --virtual-monitor 1280x720 --wayland-display "wl-install-test-$$" >"$HOME/shell.log" 2>&1 &
    local shell_pid=$! waited=0
    until grep -q 'notch window pinned' "$HOME/shell.log" || (( waited >= 30 )); do sleep 1; waited=$((waited + 1)); done
    kill "$shell_pid" 2>/dev/null || true
    wait "$shell_pid" 2>/dev/null || true
    expect "installed copy loads and pins in gnome-shell" grep -q 'notch window pinned' "$HOME/shell.log"
    expect "installed copy logs no JS errors" test -z "$(sed '/Shutting down GNOME Shell/q' "$HOME/shell.log" | grep -E 'JS ERROR|CRITICAL|nusa-island\] .*(error|failed)' || true)"

    our_key set "$schema_id" glass false
    our_key set "$schema_id" hide-delay 1500
    our_key set "$schema_id" home-slots "['media', 'meters']"
    mkdir -p "$data_dir/clips" && echo hello >"$data_dir/clips/one.txt"
    "$ROOT/tools/install/backup.sh" "$backup" >/dev/null
    expect "backup written with mode 600" test "$(stat -c %a "$backup")" = 600
    if "$ROOT/tools/install/backup.sh" "$backup" >/dev/null 2>&1; then bad "backup refuses to overwrite"; else ok "backup refuses to overwrite"; fi

    our_key set "$schema_id" glass true
    our_key reset "$schema_id" hide-delay
    our_key reset "$schema_id" home-slots
    rm -rf "$data_dir"
    "$ROOT/tools/install/restore.sh" "$backup" >/dev/null
    expect "restore brings settings back" test "$(our_key get "$schema_id" glass)/$(our_key get "$schema_id" hide-delay)/$(our_key get "$schema_id" home-slots)" = "false/1500/['media', 'meters']"
    expect "restore brings data back" test "$(cat "$data_dir/clips/one.txt" 2>/dev/null)" = hello

    local evil_dir="$HOME/evil"
    mkdir -p "$evil_dir/x"
    printf 'nusa-island-backup 1\n' >"$evil_dir/x/manifest.txt"
    touch "$evil_dir/escaped"
    tar -czf "$HOME/evil.tar.gz" -C "$evil_dir/x" manifest.txt -C "$evil_dir" --transform 's,^escaped,../escaped,' escaped
    if "$ROOT/tools/install/restore.sh" "$HOME/evil.tar.gz" >/dev/null 2>&1; then bad "restore rejects ../ members"; else ok "restore rejects ../ members"; fi
    expect "rejected restore changed nothing" test "$(our_key get "$schema_id" glass)" = false

    "$ROOT/tools/install/uninstall.sh" >/dev/null
    expect "enabled-extensions back to before" test "$(gsettings get org.gnome.shell enabled-extensions)" = "$before"
    expect "extension, binary and data removed" test ! -e "$ext_dir" -a ! -e "$HOME/.local/libexec/nusa-island" -a ! -e "$data_dir"
    expect "settings removed" test -z "$(dconf dump /org/gnome/shell/extensions/nusa-island/)"
    local leftovers
    leftovers="$(find "$HOME" -path "$HOME/.config/dconf" -prune -o -path "$HOME/backups" -prune -o -path "$HOME/.cache" -prune -o -path "$HOME/.local/share/gnome-shell" -prune -o -path "$HOME/.local/state" -prune -o -iname '*nusa*' -print)"
    expect "no nusa files left under HOME" test -z "$leftovers"
    [[ -z "$leftovers" ]] || echo "$leftovers" | sed 's/^/    /'

    if (( fails == 0 )); then echo PASS; else echo "FAIL: $fails check(s)"; return 1; fi
}

export -f inner
export ROOT
env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
    HOME="$SANDBOX/home" \
    XDG_CONFIG_HOME="$SANDBOX/home/.config" \
    XDG_DATA_HOME="$SANDBOX/home/.local/share" \
    XDG_CACHE_HOME="$SANDBOX/home/.cache" \
    XDG_STATE_HOME="$SANDBOX/home/.local/state" \
    XDG_RUNTIME_DIR="$SANDBOX/runtime" \
    dbus-run-session -- bash -c inner
