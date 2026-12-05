"""Điều khiển notch đang chạy trên phiên thật: tiến trình, pipe stdin, extension, cài đặt, màn hình.

Ghi lệnh vào stdin của tiến trình notch qua /proc/<pid>/fd/0: đó là pipe do gnome-shell giữ, mở để ghi
là ghi vào chính pipe đó. Dòng ngắn hơn PIPE_BUF được ghi nguyên khối, nên không chen vào giữa tin của
extension. Chỉ dùng để đo, không phải kênh điều khiển của sản phẩm.
"""
import json
import os
import subprocess
import time
from pathlib import Path

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio  # noqa: E402

from procstat import pids  # noqa: E402

UUID = "nusa-island@nhatnam201104.github.io"
CLIENT_NAME = "nusa-island"
SCHEMA = "org.gnome.shell.extensions.nusa-island"
SCHEMA_DIR = Path.home() / ".local/share/gnome-shell/extensions" / UUID / "schemas"
CLIENT_WAIT_S = 15.0
POLL_S = 0.2


class SessionError(RuntimeError):
    pass


def shell_pid() -> int:
    found = pids("-x", "gnome-shell")
    if not found:
        raise SessionError("gnome-shell is not running for this user")
    return found[0]


def client_pid() -> int | None:
    found = pids("-x", CLIENT_NAME)
    return found[0] if found else None


def wait_client(previous: int | None = None) -> int:
    """Chờ tiến trình notch (khác `previous`) xuất hiện, trả về pid."""
    deadline = time.monotonic() + CLIENT_WAIT_S
    while time.monotonic() < deadline:
        pid = client_pid()
        if pid is not None and pid != previous:
            return pid
        time.sleep(POLL_S)
    raise SessionError(f"notch process did not start within {CLIENT_WAIT_S:.0f} s")


class ClientPipe:
    def __init__(self, pid: int) -> None:
        target = os.readlink(f"/proc/{pid}/fd/0")
        if not target.startswith("pipe:"):
            raise SessionError(f"stdin of pid {pid} is {target}, not the extension pipe")
        self._fd = os.open(f"/proc/{pid}/fd/0", os.O_WRONLY)

    def send(self, msg: dict) -> int:
        """Gửi một tin, trả về thời điểm gửi (ns, CLOCK_MONOTONIC, cùng gốc với sysprof)."""
        line = (json.dumps(msg) + "\n").encode()
        at = time.monotonic_ns()
        os.write(self._fd, line)
        return at

    def close(self) -> None:
        os.close(self._fd)

    def __enter__(self) -> "ClientPipe":
        return self

    def __exit__(self, *_exc) -> None:
        self.close()


def _run(*args: str) -> str:
    out = subprocess.run(args, capture_output=True, text=True, check=False)
    if out.returncode != 0:
        raise SessionError(f"{' '.join(args)} failed: {out.stderr.strip()}")
    return out.stdout.strip()


def extension_enabled() -> bool:
    return UUID in _run("gnome-extensions", "list", "--enabled").split()


def extension_lists(enabled: list[str], disabled: list[str], uuid: str, on: bool) -> tuple[list[str], list[str]]:
    """enabled-extensions và disabled-extensions mới sau khi bật/tắt `uuid`. Không sửa danh sách đầu vào."""
    add_to, remove_from = (enabled, disabled) if on else (disabled, enabled)
    added = add_to if uuid in add_to else [*add_to, uuid]
    removed = [u for u in remove_from if u != uuid]
    return (added, removed) if on else (removed, added)


def _write_extension_setting(on: bool) -> None:
    """Ghi thẳng vào gsettings khi gnome-shell không nhận lệnh (đang đăng xuất, tắt máy).
    Lần đăng nhập sau extension sẽ ở đúng trạng thái."""
    settings = Gio.Settings.new("org.gnome.shell")
    enabled, disabled = extension_lists(settings.get_strv("enabled-extensions"),
                                        settings.get_strv("disabled-extensions"), UUID, on)
    settings.set_strv("enabled-extensions", enabled)
    settings.set_strv("disabled-extensions", disabled)
    Gio.Settings.sync()


def set_extension(on: bool) -> None:
    try:
        _run("gnome-extensions", "enable" if on else "disable", UUID)
    except SessionError:
        _write_extension_setting(on)
        raise


def get_glass() -> bool:
    return _run("gsettings", "--schemadir", str(SCHEMA_DIR), "get", SCHEMA, "glass") == "true"


def set_glass(on: bool) -> None:
    _run("gsettings", "--schemadir", str(SCHEMA_DIR), "set", SCHEMA, "glass", "true" if on else "false")


def primary_output() -> tuple[str, float]:
    """(connector, tần số quét Hz) của màn hình chính, đọc từ org.gnome.Mutter.DisplayConfig."""
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    reply = bus.call_sync("org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig",
                          "org.gnome.Mutter.DisplayConfig", "GetCurrentState", None, None,
                          Gio.DBusCallFlags.NONE, -1, None).unpack()
    _serial, monitors, logical, _props = reply
    primary = next((lm for lm in logical if lm[4]), None)
    if primary is None:
        raise SessionError("no primary logical monitor")
    connector = primary[5][0][0]
    for spec, modes, _mprops in monitors:
        if spec[0] != connector:
            continue
        current = next((m for m in modes if m[6].get("is-current")), None)
        if current is None:
            raise SessionError(f"{connector} has no current mode")
        return connector, current[3]
    raise SessionError(f"primary connector {connector} not in monitor list")
