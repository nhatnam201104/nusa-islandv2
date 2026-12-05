"""Đọc các mốc (mark) trong file capture của sysprof, không cần libsysprof.

Định dạng lấy từ /usr/include/sysprof-6/sysprof-capture-types.h (sysprof 50):
header 256 byte, rồi các frame nối tiếp, mỗi frame bắt đầu bằng
`{u16 len; i16 cpu; i32 pid; i64 time; u32 type:8; u32 padding}` (24 byte).
Frame mark (type 10) có thêm `i64 duration; char group[24]; char name[40]; char message[]`.
Chỉ hỗ trợ capture little-endian (máy x86_64 ghi ra).
"""
import struct
from dataclasses import dataclass
from pathlib import Path

MAGIC = 0xFDCA975E
HEADER_SIZE = 256
FRAME_HEADER = struct.Struct("<HhiqI")
FRAME_HEADER_SIZE = 24
FRAME_MARK = 10
_MARK_FIXED = struct.Struct("<q24s40s")


class SyscapError(ValueError):
    """File không phải capture sysprof hợp lệ."""


@dataclass(frozen=True)
class Mark:
    time_ns: int
    duration_ns: int
    group: str
    name: str
    message: str
    pid: int


def _cstr(raw: bytes) -> str:
    return raw.split(b"\0", 1)[0].decode("utf-8", errors="replace")


def _check_header(data: bytes) -> None:
    if len(data) < HEADER_SIZE:
        raise SyscapError("file shorter than the sysprof header")
    magic, flags = struct.unpack_from("<II", data, 0)
    if magic != MAGIC:
        raise SyscapError(f"bad magic {magic:#x}, not a sysprof capture")
    if not flags & (1 << 8):
        raise SyscapError("big-endian captures are not supported")


def _parse_mark(data: bytes, offset: int, length: int, time_ns: int, pid: int) -> Mark:
    body = offset + FRAME_HEADER_SIZE
    if length < FRAME_HEADER_SIZE + _MARK_FIXED.size:
        raise SyscapError(f"mark frame at {offset} is too short ({length} bytes)")
    duration, group, name = _MARK_FIXED.unpack_from(data, body)
    message = data[body + _MARK_FIXED.size:offset + length]
    return Mark(time_ns, duration, _cstr(group), _cstr(name), _cstr(message), pid)


def read_marks(path: Path) -> list[Mark]:
    """Mọi mark trong file, theo thứ tự ghi. Frame khác bị bỏ qua."""
    data = Path(path).read_bytes()
    _check_header(data)
    marks: list[Mark] = []
    offset = HEADER_SIZE
    while offset + FRAME_HEADER_SIZE <= len(data):
        length, _cpu, pid, time_ns, kind = FRAME_HEADER.unpack_from(data, offset)
        if length == 0:
            break  # phần đệm cuối file
        if length < FRAME_HEADER_SIZE or offset + length > len(data):
            raise SyscapError(f"frame at {offset} has invalid length {length}")
        if kind & 0xFF == FRAME_MARK:
            marks.append(_parse_mark(data, offset, length, time_ns, pid))
        offset += length
    if offset < len(data) and any(data[offset:]):
        raise SyscapError(f"truncated frame at {offset}")
    return marks
