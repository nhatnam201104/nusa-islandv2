"""Spring tắt dần cho animation hình dạng notch, chạy theo frame clock của GTK."""
import math

from .metrics import SPRING_DAMPING, SPRING_RESPONSE_S

# Bước tích phân tối đa: frame clock có thể nhảy (cửa sổ bị ẩn) và làm spring nổ.
_MAX_STEP_S = 1 / 60
_REST_DISTANCE = 0.25
_REST_VELOCITY = 2.0


class Spring:
    """Một giá trị vô hướng đuổi theo `target`. Gọi `step(dt)` mỗi khung, `is_resting` khi đã dừng."""

    def __init__(self, value: float, response_s: float = SPRING_RESPONSE_S, damping: float = SPRING_DAMPING) -> None:
        self.value = value
        self.target = value
        self.velocity = 0.0
        omega = 2 * math.pi / response_s
        self._stiffness = omega * omega
        self._friction = 2 * damping * omega

    @property
    def is_resting(self) -> bool:
        return abs(self.target - self.value) < _REST_DISTANCE and abs(self.velocity) < _REST_VELOCITY

    def jump(self, value: float) -> None:
        self.value = self.target = value
        self.velocity = 0.0

    def step(self, dt: float) -> None:
        while dt > 0:
            h = min(dt, _MAX_STEP_S)
            accel = self._stiffness * (self.target - self.value) - self._friction * self.velocity
            self.velocity += accel * h  # Euler bán ẩn: ổn định với spring cứng
            self.value += self.velocity * h
            dt -= h
        if self.is_resting:
            self.jump(self.target)


class Fade:
    """Nội suy tuyến tính 0→1 trong `duration_s`, bắt đầu sau `delay_s`."""

    def __init__(self, duration_s: float, delay_s: float = 0.0) -> None:
        self._duration = max(duration_s, 1e-3)
        self._elapsed = -delay_s

    @property
    def value(self) -> float:
        return min(max(self._elapsed / self._duration, 0.0), 1.0)

    @property
    def is_done(self) -> bool:
        return self._elapsed >= self._duration

    def step(self, dt: float) -> None:
        self._elapsed += dt
