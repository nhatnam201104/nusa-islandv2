#!/usr/bin/env python3
"""In bề rộng vùng đen của notch theo từng khung video, để đo lại đường cong chuyển động.

Dùng: tools/video-notch-width.py docs/notchnook-pro-20261104.mp4 [hàng_y] [ngưỡng_sáng]
Mỗi dòng: `số_khung bề_rộng_px` (0 nếu điểm giữa hàng không tối). Cần ffmpeg.
Hàng mặc định y = 26 px video: dưới mép màn hình (y = 6) và dưới tai, cắt ngang thân notch.
Lưu ý: video có khung lặp (bản ghi gốc dưới 30 fps), bỏ các khung lặp trước khi fit.
"""
import subprocess
import sys

FRAME_WIDTH = 1600


def dark_run_width(row: bytes, threshold: int) -> int:
    center = len(row) // 2
    if row[center] > threshold:
        return 0
    left = right = center
    while left > 0 and row[left - 1] <= threshold:
        left -= 1
    while right < len(row) - 1 and row[right + 1] <= threshold:
        right += 1
    return right - left + 1


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    video = sys.argv[1]
    row_y = int(sys.argv[2]) if len(sys.argv) > 2 else 26
    threshold = int(sys.argv[3]) if len(sys.argv) > 3 else 40
    # Cắt 2 hàng (yuv420 cần chiều cao chẵn), chỉ dùng hàng đầu.
    cmd = ["ffmpeg", "-v", "error", "-i", video,
           "-vf", f"format=gray,crop={FRAME_WIDTH}:2:0:{row_y}", "-f", "rawvideo", "-"]
    try:
        raw = subprocess.run(cmd, capture_output=True, check=True).stdout
    except (OSError, subprocess.CalledProcessError) as e:
        print(f"ffmpeg failed: {e}", file=sys.stderr)
        return 1
    stride = 2 * FRAME_WIDTH
    for i in range(len(raw) // stride):
        print(i, dark_run_width(raw[i * stride:i * stride + FRAME_WIDTH], threshold))
    return 0


if __name__ == "__main__":
    sys.exit(main())
