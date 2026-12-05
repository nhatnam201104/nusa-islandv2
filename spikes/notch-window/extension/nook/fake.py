"""Dữ liệu giả cho các màn demo. Chữ, bài hát, sự kiện và kịch bản đều tự đặt, không lấy từ bản gốc."""
import calendar
import datetime as dt
from dataclasses import dataclass

TRACK_TITLE = "Đêm Trên Phố Cũ"
TRACK_ARTIST = "Nhóm Gió Bắc"
TRACK_ELAPSED = "1:10"
TRACK_REMAINING = "-2:36"
TRACK_RATIO = 0.32

OUTPUTS = [
    ("computer-symbolic", "Loa laptop (Realtek)", True),
    ("video-display-symbolic", "Màn hình ASUS MB166", False),
    ("audio-speakers-symbolic", "Tai nghe Bluetooth", False),
]

MIXER = [
    ("audio-volume-high-symbolic", "Loa laptop", 0.69),
    ("folder-music-symbolic", "Trình nghe nhạc", 1.0),
    ("utilities-terminal-symbolic", "Terminal", 1.0),
]

CPU_PERCENT = 21
RAM_PERCENT = 78
CPU_SAMPLES = [0.02, 0.03, 0.02, 0.05, 0.03, 0.06, 0.04, 0.18, 0.12, 0.26, 0.14, 0.31, 0.2, 0.24]
RAM_SAMPLES = [0.76, 0.78, 0.77, 0.79, 0.78, 0.8, 0.79, 0.81, 0.8, 0.8]

LYRICS = [
    "Đèn khuya hắt lên vai áo cũ",
    "phố vắng nghe gió kể chuyện xưa",
    "Mình đi qua những ngày rất vội",
    "để lại nhau nơi góc phố mưa",
    "Còn ai đứng đợi bên hiên đó",
    "giữ giùm nhau một chút bình yên",
]
LYRICS_CURRENT = 2

PROMPTER_DOC = "Giới thiệu dự án"
PROMPTER_TEXT = (
    "Chào bạn! Đây là bản dựng thử notch cho GNOME. Nó biến mép trên màn hình thành chỗ "
    "để nhạc, tệp, lịch, ghi chú và việc cần làm. Mọi thứ bạn sao chép đều được lưu lại "
    "trong lịch sử clipboard, và bạn có thể mở lại bất cứ lúc nào."
)
PROMPTER_HINT_TITLE = "Bấm Bắt đầu rồi đọc theo"
PROMPTER_HINT_BODY = "Đếm ngược 3 giây để bạn kịp chuẩn bị."


@dataclass(frozen=True)
class Event:
    section: str
    title: str
    detail: str
    is_all_day: bool


EVENTS = [
    Event("THỨ BẢY, 6/12", "Khám răng định kỳ (phòng 204)", "17:30 – 17:45", False),
    Event("THỨ NĂM, 11/12", "Hạn nộp báo cáo quý", "Cả ngày", True),
]

WEEKDAYS_SHORT = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"]


def today() -> dt.date:
    return dt.date.today()


def month_grid(day: dt.date) -> list[list[int]]:
    """Các tuần của tháng, bắt đầu thứ Hai, 0 = ô trống."""
    return calendar.Calendar(firstweekday=0).monthdayscalendar(day.year, day.month)


def week_strip(day: dt.date) -> list[dt.date]:
    """7 ngày quanh hôm nay cho dải lịch ở màn Nook (hôm nay ở cột thứ 3)."""
    return [day + dt.timedelta(days=offset) for offset in range(-2, 5)]


def event_days(day: dt.date) -> set[int]:
    """Ngày có chấm sự kiện trong tháng (giả)."""
    return {d for d in (2, 3, day.day, day.day + 1, 11, 17, 19, 24, 26) if 1 <= d <= 31}
